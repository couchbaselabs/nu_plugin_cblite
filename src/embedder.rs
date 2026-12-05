//! Local text embedders: a sentence-embedding model plus its tokenizer, run inside the plugin.
//!
//! A model such as all-MiniLM-L6-v2 (the ONNX export, with its `tokenizer.json`) turns a text into a
//! vector, so no embedding server is needed: `cbl embedder register` loads one, `cbl embed` uses it,
//! and the same embedder can be called from a query with `PREDICTION(name, {"text": ...}).embedding`.
//!
//! Two runtimes run the models:
//!
//! - **ONNX** (`.onnx`), with `tract`, a pure Rust runtime: nothing to install.
//! - **LiteRT** (`.tflite`), with Google's LiteRT, for the models that `tract` can't load, such as the
//!   MediaPipe BERT embedder (quantized weights). Needs the `litert` cargo feature and the LiteRT
//!   library (`libLiteRt.dll`, `libLiteRt.so`...) next to the plugin. Such a model carries its
//!   tokenizer vocabulary (MediaPipe models attach `vocab.txt` to the file), so no tokenizer file is
//!   needed.
//!
//! The model has the inputs of a BERT-style model (ids, attention mask, and token types when it has
//! them) and either a token-level output `[1, sequence, dim]`, which is pooled (mean over the tokens
//! that aren't padding, or the first token), or a sentence-level output `[1, dim]`. Sequences are
//! padded to the model's length, with the attention mask telling the model which tokens are real, so
//! a text gives the same vector whatever the padding.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use tokenizers::{Tokenizer, TruncationParams};
use tract_onnx::prelude::*;

/// How the token vectors of a model with a token-level output become one vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pooling {
    /// The mean of the vectors of the real (not padding) tokens.
    Mean,
    /// The vector of the first token (`[CLS]`).
    Cls,
}

impl Pooling {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "mean" => Ok(Self::Mean),
            "cls" => Ok(Self::Cls),
            other => Err(format!("'{other}' is not a pooling: use mean or cls")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Mean => "mean",
            Self::Cls => "cls",
        }
    }
}

// ── Runtimes ──────────────────────────────────────────────────────────────────

/// What a model gave back: the shape (`[1, dim]` or `[1, tokens, dim]`) and the numbers.
struct Output {
    shape: Vec<usize>,
    values: Vec<f32>,
}

/// Something that runs a model on one padded text.
trait Runner: Send + Sync {
    fn runtime(&self) -> &'static str;
    /// The number of tokens the model takes.
    fn length(&self) -> usize;
    fn run(&self, ids: &[i64], mask: &[i64], type_ids: &[i64]) -> Result<Output, String>;
}

/// What a model input is for, from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputKind {
    Ids,
    Mask,
    TypeIds,
}

struct OnnxRunner {
    plan: TypedRunnableModel<TypedModel>,
    inputs: Vec<InputKind>,
    length: usize,
}

impl OnnxRunner {
    fn load(model: &Path, length: usize) -> Result<Self, String> {
        let mut graph = tract_onnx::onnx()
            .model_for_path(model)
            .map_err(|e| format!("can't load the model: {e}"))?;
        let outlets = graph.input_outlets().map_err(|e| e.to_string())?.to_vec();
        let mut inputs = Vec::new();
        for (position, outlet) in outlets.iter().enumerate() {
            let name = graph.node(outlet.node).name.to_ascii_lowercase();
            let kind = if name.contains("input_ids") {
                InputKind::Ids
            } else if name.contains("attention_mask") {
                InputKind::Mask
            } else if name.contains("token_type_ids") {
                InputKind::TypeIds
            } else {
                return Err(format!(
                    "the model has an input called '{name}': expected input_ids, attention_mask and token_type_ids"
                ));
            };
            graph
                .set_input_fact(
                    position,
                    InferenceFact::dt_shape(i64::datum_type(), tvec!(1, length)),
                )
                .map_err(|e| e.to_string())?;
            inputs.push(kind);
        }
        if !inputs.contains(&InputKind::Ids) {
            return Err("the model has no input_ids input".into());
        }
        let plan = graph
            .into_optimized()
            .map_err(|e| format!("can't optimise the model: {e}"))?
            .into_runnable()
            .map_err(|e| format!("can't compile the model: {e}"))?;
        Ok(Self {
            plan,
            inputs,
            length,
        })
    }
}

impl Runner for OnnxRunner {
    fn runtime(&self) -> &'static str {
        "onnx"
    }

    fn length(&self) -> usize {
        self.length
    }

    fn run(&self, ids: &[i64], mask: &[i64], type_ids: &[i64]) -> Result<Output, String> {
        let tensor = |values: &[i64]| -> Result<TValue, String> {
            Ok(
                tract_ndarray::Array2::from_shape_vec((1, self.length), values.to_vec())
                    .map_err(|e| e.to_string())?
                    .into_tensor()
                    .into_tvalue(),
            )
        };
        let mut model_inputs: TVec<TValue> = tvec!();
        for kind in &self.inputs {
            model_inputs.push(tensor(match kind {
                InputKind::Ids => ids,
                InputKind::Mask => mask,
                InputKind::TypeIds => type_ids,
            })?);
        }
        let outputs = self
            .plan
            .run(model_inputs)
            .map_err(|e| format!("the model failed: {e}"))?;
        let output = outputs
            .first()
            .ok_or("the model has no output")?
            .to_array_view::<f32>()
            .map_err(|e| format!("the model's output isn't float32: {e}"))?;
        Ok(Output {
            shape: output.shape().to_vec(),
            values: output.iter().copied().collect(),
        })
    }
}

#[cfg(feature = "litert")]
struct LitertRunner {
    /// For the buffers (the compiled model has its own).
    env: litert::Environment,
    compiled: Mutex<litert::CompiledModel>,
    inputs: Vec<litert::TensorShape>,
    /// What each input is for, by its name.
    roles: Vec<InputKind>,
    outputs: Vec<litert::TensorShape>,
    length: usize,
}

/// The names of the inputs of the first signature of a model, with the C API (the safe wrapper
/// doesn't give them).
#[cfg(feature = "litert")]
fn litert_input_names(model: &Path) -> Result<Vec<String>, String> {
    use litert_sys as sys;
    use std::ffi::{CStr, CString};

    let path = CString::new(model.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let mut raw_model: sys::LiteRtModel = std::ptr::null_mut();
    let mut names = Vec::new();
    // SAFETY: the pointers come from the C API, which owns them until the model is destroyed
    let result = unsafe {
        let mut status = sys::LiteRtCreateModelFromFile(path.as_ptr(), &mut raw_model);
        if status == 0 {
            let mut signature: sys::LiteRtSignature = std::ptr::null_mut();
            status = sys::LiteRtGetModelSignature(raw_model, 0, &mut signature);
            let mut count: sys::LiteRtParamIndex = 0;
            if status == 0 {
                status = sys::LiteRtGetNumSignatureInputs(signature, &mut count);
            }
            for i in 0..count {
                if status != 0 {
                    break;
                }
                let mut name: *const std::os::raw::c_char = std::ptr::null();
                status = sys::LiteRtGetSignatureInputName(signature, i, &mut name);
                if status == 0 && !name.is_null() {
                    names.push(CStr::from_ptr(name).to_string_lossy().into_owned());
                }
            }
        }
        if !raw_model.is_null() {
            sys::LiteRtDestroyModel(raw_model);
        }
        status
    };
    if result != 0 {
        return Err(format!(
            "can't read the names of the inputs (status {result})"
        ));
    }
    Ok(names)
}

/// What an input is for, from its name: `input_ids` or `ids`, `attention_mask` or `mask`,
/// `token_type_ids` or `segment_ids`.
// Used by the LiteRT embedder (and tests); unused with `enterprise` alone.
#[cfg_attr(not(feature = "litert"), allow(dead_code))]
fn input_role(name: &str) -> Option<InputKind> {
    let name = name.to_ascii_lowercase();
    if name.contains("mask") {
        Some(InputKind::Mask)
    } else if name.contains("type") || name.contains("segment") {
        Some(InputKind::TypeIds)
    } else if name.contains("ids") || name.contains("text") || name == "input" {
        Some(InputKind::Ids)
    } else {
        None
    }
}

#[cfg(feature = "litert")]
impl LitertRunner {
    fn load(model_path: &Path) -> Result<Self, String> {
        use litert::{CompilationOptions, CompiledModel, ElementType, Environment, Model};
        let fail = |what: &'static str| move |e: litert::Error| format!("{what}: {e}");

        // LiteRT logs a lot at info level, on the plugin's stderr. Quiet by default; set
        // CBL_LITERT_LOG to debug|verbose|info|warning|error|silent to change it. Only builds of
        // LiteRT that export the logger symbols (macOS today) honour this: elsewhere the call
        // returns Unsupported and the runtime keeps its own default.
        let severity = match std::env::var("CBL_LITERT_LOG")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "debug" => litert::LogSeverity::Debug,
            "verbose" => litert::LogSeverity::Verbose,
            "info" => litert::LogSeverity::Info,
            "warning" => litert::LogSeverity::Warning,
            "silent" => litert::LogSeverity::Silent,
            _ => litert::LogSeverity::Error,
        };
        let _ = litert::set_global_log_severity(severity);
        let model = Model::from_file(model_path).map_err(fail("can't load the model"))?;
        let signature = model.signature(0).map_err(fail("can't read the model"))?;
        let mut inputs = Vec::new();
        for i in 0..signature
            .input_count()
            .map_err(fail("can't read the model"))?
        {
            inputs.push(
                signature
                    .input_shape(i)
                    .map_err(fail("can't read the model"))?,
            );
        }
        let mut outputs = Vec::new();
        for i in 0..signature
            .output_count()
            .map_err(fail("can't read the model"))?
        {
            outputs.push(
                signature
                    .output_shape(i)
                    .map_err(fail("can't read the model"))?,
            );
        }

        let names = litert_input_names(model_path)?;
        let roles = names
            .iter()
            .map(|name| {
                input_role(name).ok_or_else(|| {
                    format!("the model has an input called '{name}': expected ids, mask and segment (token type) inputs")
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if roles.len() != inputs.len() || !roles.contains(&InputKind::Ids) {
            return Err(format!("can't tell what the inputs {names:?} are for"));
        }
        if !(1..=3).contains(&inputs.len()) {
            return Err(format!(
                "the model has {} inputs: expected ids and, optionally, a mask and token types",
                inputs.len()
            ));
        }
        let length = match inputs[0].dims.as_slice() {
            [1, length] if *length > 0 => *length as usize,
            other => {
                return Err(format!(
                    "the first input has the shape {other:?}: expected [1, tokens]"
                ));
            }
        };
        for (i, shape) in inputs.iter().enumerate() {
            let fits = matches!(shape.element_type, ElementType::Int32 | ElementType::Int64)
                && shape.dims == [1, length as i32];
            if !fits {
                return Err(format!(
                    "input {i} is {:?} {:?}: expected int32 or int64 and [1, {length}]",
                    shape.element_type, shape.dims
                ));
            }
        }
        match outputs.first() {
            Some(output) if output.element_type == ElementType::Float32 => {}
            _ => return Err("the model's first output isn't float32".into()),
        }

        let compiled = CompiledModel::new(
            Environment::new().map_err(fail("can't start LiteRT"))?,
            model,
            &CompilationOptions::new().map_err(fail("can't start LiteRT"))?,
        )
        .map_err(fail("can't compile the model"))?;
        Ok(Self {
            env: Environment::new().map_err(fail("can't start LiteRT"))?,
            compiled: Mutex::new(compiled),
            inputs,
            roles,
            outputs,
            length,
        })
    }
}

#[cfg(feature = "litert")]
impl Runner for LitertRunner {
    fn runtime(&self) -> &'static str {
        "litert"
    }

    fn length(&self) -> usize {
        self.length
    }

    fn run(&self, ids: &[i64], mask: &[i64], type_ids: &[i64]) -> Result<Output, String> {
        use litert::{ElementType, TensorBuffer};
        let fail = |e: litert::Error| e.to_string();

        // inputs are, in the order of BERT models, the ids, the mask and the token types
        let mut inputs = Vec::new();
        for (i, shape) in self.inputs.iter().enumerate() {
            let values = match self.roles[i] {
                InputKind::Ids => ids,
                InputKind::Mask => mask,
                InputKind::TypeIds => type_ids,
            };
            let mut buffer = TensorBuffer::managed_host(&self.env, shape).map_err(fail)?;
            match shape.element_type {
                ElementType::Int32 => {
                    let mut data = buffer.lock_for_write::<i32>().map_err(fail)?;
                    for (slot, value) in data.iter_mut().zip(values) {
                        *slot = *value as i32;
                    }
                }
                _ => {
                    let mut data = buffer.lock_for_write::<i64>().map_err(fail)?;
                    data.copy_from_slice(values);
                }
            }
            inputs.push(buffer);
        }
        let mut outputs = Vec::new();
        for shape in &self.outputs {
            outputs.push(TensorBuffer::managed_host(&self.env, shape).map_err(fail)?);
        }
        self.compiled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .run(&mut inputs, &mut outputs)
            .map_err(|e| format!("the model failed: {e}"))?;

        let values = outputs[0].lock_for_read::<f32>().map_err(fail)?.to_vec();
        Ok(Output {
            shape: self.outputs[0]
                .dims
                .iter()
                .map(|d| (*d).max(0) as usize)
                .collect(),
            values,
        })
    }
}

// ── The vocabulary attached to a model, and a tokenizer made from it ──────────

/// A file stored (not compressed) in a zip archive attached to the end of `data`, as MediaPipe does
/// to its models (`vocab.txt`, the metadata...).
// Used by the LiteRT embedder (and tests); unused with `enterprise` alone.
#[cfg_attr(not(feature = "litert"), allow(dead_code))]
fn attached_file(data: &[u8], wanted: &str) -> Result<Vec<u8>, String> {
    let u16_at = |o: usize| -> Result<usize, String> {
        data.get(o..o + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
            .ok_or_else(|| "the attached archive is damaged".to_string())
    };
    let u32_at = |o: usize| -> Result<usize, String> {
        data.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| "the attached archive is damaged".to_string())
    };

    let last = data
        .len()
        .checked_sub(22)
        .ok_or("the model has no attached archive")?;
    let first = last.saturating_sub(65535);
    let eocd = (first..=last)
        .rev()
        .find(|i| data[*i..*i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("the model has no attached archive")?;
    let entries = u16_at(eocd + 10)?;
    let directory_size = u32_at(eocd + 12)?;
    let directory_offset = u32_at(eocd + 16)?;
    // offsets in the archive count from where the archive starts, not from the start of the file
    let start = eocd
        .checked_sub(directory_size + directory_offset)
        .ok_or("the attached archive is damaged")?;

    let mut position = start + directory_offset;
    for _ in 0..entries {
        if data.get(position..position + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("the attached archive is damaged".into());
        }
        let method = u16_at(position + 10)?;
        let size = u32_at(position + 20)?;
        let (name_length, extra, comment) = (
            u16_at(position + 28)?,
            u16_at(position + 30)?,
            u16_at(position + 32)?,
        );
        let local = start + u32_at(position + 42)?;
        let name = data
            .get(position + 46..position + 46 + name_length)
            .ok_or("the attached archive is damaged")?;
        if name == wanted.as_bytes() {
            if method != 0 {
                return Err(format!(
                    "{wanted} is compressed in the attached archive: not supported"
                ));
            }
            let begin = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
            return data
                .get(begin..begin + size)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| "the attached archive is damaged".to_string());
        }
        position += 46 + name_length + extra + comment;
    }
    Err(format!("the attached archive has no {wanted}"))
}

/// A BERT WordPiece tokenizer (lower-casing, `[CLS]` ... `[SEP]`) from a `vocab.txt`.
// Used by the LiteRT embedder (and tests); unused with `enterprise` alone.
#[cfg_attr(not(feature = "litert"), allow(dead_code))]
fn tokenizer_from_vocab(vocab: &str) -> Result<Tokenizer, String> {
    use tokenizers::{
        models::wordpiece::WordPiece, normalizers::BertNormalizer,
        pre_tokenizers::bert::BertPreTokenizer, processors::bert::BertProcessing,
    };
    let ids: HashMap<String, u32> = vocab
        .lines()
        .enumerate()
        .map(|(i, token)| (token.trim_end_matches('\r').to_string(), i as u32))
        .collect();
    let id = |token: &str| {
        ids.get(token)
            .copied()
            .ok_or_else(|| format!("the vocabulary has no {token}"))
    };
    let (cls, sep) = (id("[CLS]")?, id("[SEP]")?);
    let model = WordPiece::builder()
        .vocab(
            ids.iter()
                .map(|(token, id)| (token.clone(), *id))
                .collect::<ahash::AHashMap<_, _>>(),
        )
        .unk_token("[UNK]".into())
        .build()
        .map_err(|e| format!("can't use the vocabulary: {e}"))?;
    let mut tokenizer = Tokenizer::new(model);
    tokenizer.with_normalizer(Some(BertNormalizer::new(true, true, None, true)));
    tokenizer.with_pre_tokenizer(Some(BertPreTokenizer));
    tokenizer.with_post_processor(Some(BertProcessing::new(
        ("[SEP]".into(), sep),
        ("[CLS]".into(), cls),
    )));
    Ok(tokenizer)
}

/// The tokenizer of a model that carries its vocabulary (see [`attached_file`]).
// Used by the LiteRT embedder (and tests); unused with `enterprise` alone.
#[cfg_attr(not(feature = "litert"), allow(dead_code))]
fn tokenizer_from_model(model: &Path) -> Result<Tokenizer, String> {
    let data = std::fs::read(model).map_err(|e| format!("can't read the model: {e}"))?;
    let vocab = attached_file(&data, "vocab.txt")
        .map_err(|e| format!("{e}: give the tokenizer.json of the model (--tokenizer)"))?;
    tokenizer_from_vocab(&String::from_utf8_lossy(&vocab))
}

// ── Embedders ─────────────────────────────────────────────────────────────────

pub struct Embedder {
    tokenizer: Tokenizer,
    runner: Box<dyn Runner>,
    pooling: Pooling,
    normalize: bool,
    dimension: usize,
    pub model_path: String,
}

impl Embedder {
    /// Loads a model and its tokenizer. Loading embeds a short text once, which finds the dimension
    /// and checks that the pieces fit together.
    ///
    /// The runtime follows the file: `.tflite` is run by LiteRT (and takes the tokenizer from the
    /// model when none is given), anything else is ONNX. `max_length` defaults to 128 for ONNX and
    /// is fixed by the model for LiteRT.
    pub fn load(
        model: &Path,
        tokenizer: Option<&Path>,
        max_length: Option<usize>,
        pooling: Pooling,
        normalize: bool,
    ) -> Result<Self, String> {
        let from_file = |path: &Path| {
            Tokenizer::from_file(path).map_err(|e| format!("can't read the tokenizer: {e}"))
        };
        let is_tflite = model
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tflite"));

        let (runner, mut tokenizer): (Box<dyn Runner>, Tokenizer) = if is_tflite {
            #[cfg(feature = "litert")]
            {
                let runner = LitertRunner::load(model)?;
                if let Some(requested) = max_length.filter(|l| *l != runner.length) {
                    return Err(format!(
                        "this model takes {} tokens: its length can't be set to {requested}",
                        runner.length
                    ));
                }
                let tokenizer = match tokenizer {
                    Some(path) => from_file(path)?,
                    None => tokenizer_from_model(model)?,
                };
                (Box::new(runner), tokenizer)
            }
            #[cfg(not(feature = "litert"))]
            {
                let _ = (tokenizer, max_length);
                return Err(
                    "this build of the plugin can't run .tflite models: build it with --features litert"
                        .into(),
                );
            }
        } else {
            let length = max_length.unwrap_or(128);
            if length < 3 {
                return Err("the maximum length must be at least 3 tokens".into());
            }
            let tokenizer =
                from_file(tokenizer.ok_or("an ONNX model needs a tokenizer.json (--tokenizer)")?)?;
            (Box::new(OnnxRunner::load(model, length)?), tokenizer)
        };

        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: runner.length(),
                ..Default::default()
            }))
            .map_err(|e| format!("can't set the truncation: {e}"))?;
        tokenizer.with_padding(None);

        let mut embedder = Self {
            tokenizer,
            runner,
            pooling,
            normalize,
            dimension: 0,
            model_path: model.display().to_string(),
        };
        embedder.dimension = embedder.embed("dimension probe")?.len();
        Ok(embedder)
    }

    pub fn dimension(&self) -> usize {
        self.dimension
    }

    pub fn max_length(&self) -> usize {
        self.runner.length()
    }

    /// `onnx` or `litert`.
    pub fn runtime(&self) -> &'static str {
        self.runner.runtime()
    }

    pub fn pooling(&self) -> Pooling {
        self.pooling
    }

    pub fn normalizes(&self) -> bool {
        self.normalize
    }

    /// The vector of a text. A text longer than the maximum length is cut.
    pub fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let length = self.runner.length();
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|e| format!("can't tokenize the text: {e}"))?;
        let real = encoding.get_ids().len().min(length);
        let pad = |values: &[u32]| -> Vec<i64> {
            let mut out: Vec<i64> = values.iter().take(real).map(|v| i64::from(*v)).collect();
            out.resize(length, 0);
            out
        };
        let mask = pad(encoding.get_attention_mask());
        let output = self.runner.run(
            &pad(encoding.get_ids()),
            &mask,
            &pad(encoding.get_type_ids()),
        )?;

        let mut vector: Vec<f32> = match output.shape.as_slice() {
            // one vector per token: pool them
            [1, tokens, dim] if *tokens == length => match self.pooling {
                Pooling::Cls => output.values[..*dim].to_vec(),
                Pooling::Mean => {
                    let kept: Vec<usize> = (0..*tokens).filter(|t| mask[*t] == 1).collect();
                    let count = kept.len().max(1) as f32;
                    (0..*dim)
                        .map(|d| {
                            kept.iter().map(|t| output.values[t * dim + d]).sum::<f32>() / count
                        })
                        .collect()
                }
            },
            // already one vector
            [1, _] => output.values,
            other => {
                return Err(format!(
                    "the model's output has the shape {other:?}: expected [1, {length}, dim] or [1, dim]"
                ));
            }
        };
        if self.normalize {
            let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                vector.iter_mut().for_each(|x| *x /= norm);
            }
        }
        Ok(vector)
    }
}

// ── The embedders that are registered, by name ────────────────────────────────

fn registry() -> &'static Mutex<HashMap<String, Arc<Embedder>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<Embedder>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register(name: &str, embedder: Embedder) -> Arc<Embedder> {
    let embedder = Arc::new(embedder);
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.to_string(), Arc::clone(&embedder));
    embedder
}

pub fn get(name: &str) -> Option<Arc<Embedder>> {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .cloned()
}

pub fn unregister(name: &str) -> bool {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(name)
        .is_some()
}

/// The registered embedders, by name.
pub fn list() -> Vec<(String, Arc<Embedder>)> {
    let mut all: Vec<_> = registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(name, embedder)| (name.clone(), Arc::clone(embedder)))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/embedder")
            .join(name)
    }

    fn load(max_length: usize, pooling: Pooling, normalize: bool) -> Embedder {
        Embedder::load(
            &fixture("model.onnx"),
            Some(&fixture("tokenizer.json")),
            Some(max_length),
            pooling,
            normalize,
        )
        .expect("the fixture embedder loads")
    }

    fn dot(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    #[test]
    fn a_text_becomes_a_unit_vector_of_the_models_dimension() {
        let embedder = load(16, Pooling::Mean, true);
        assert_eq!(embedder.dimension(), 16);
        assert_eq!(embedder.runtime(), "onnx");
        let v = embedder.embed("the cat").unwrap();
        assert_eq!(v.len(), 16);
        assert!((dot(&v, &v) - 1.0).abs() < 1e-5, "unit length");
    }

    #[test]
    fn texts_that_share_words_are_closer() {
        let embedder = load(16, Pooling::Mean, true);
        let cats = embedder.embed("cat cat dog").unwrap();
        let more_cats = embedder.embed("cat dog").unwrap();
        let databases = embedder.embed("database sync peer").unwrap();
        // every text has the [CLS] and [SEP] tokens, which is why unrelated texts aren't at 0
        let (related, unrelated) = (dot(&cats, &more_cats), dot(&cats, &databases));
        assert!(related > 0.8, "{related}");
        assert!(unrelated < 0.5, "{unrelated}");
        assert!(related > unrelated + 0.4, "{related} vs {unrelated}");
        // the same text gives the same vector
        assert_eq!(embedder.embed("cat dog").unwrap(), more_cats);
    }

    #[test]
    fn padding_does_not_change_the_vector() {
        let short = load(8, Pooling::Mean, true)
            .embed("peer replicate database")
            .unwrap();
        let long = load(64, Pooling::Mean, true)
            .embed("peer replicate database")
            .unwrap();
        for (a, b) in short.iter().zip(&long) {
            assert!((a - b).abs() < 1e-6, "{short:?} vs {long:?}");
        }
    }

    #[test]
    fn a_text_longer_than_the_maximum_is_cut_not_refused() {
        let embedder = load(5, Pooling::Mean, true);
        let v = embedder
            .embed("cat dog sync database peer replicate blob image")
            .unwrap();
        assert_eq!(v.len(), 16);
        // [CLS] cat dog sync [SEP]: only the first words are kept
        let kept = embedder.embed("cat dog sync").unwrap();
        assert_eq!(v, kept);
    }

    #[test]
    fn pooling_and_normalization_are_options() {
        // the token vectors are unit vectors e_i: cls is [CLS], whatever the text says
        let cls = load(16, Pooling::Cls, true).embed("cat dog").unwrap();
        assert!((cls[2] - 1.0).abs() < 1e-6, "{cls:?}");
        // without normalization the mean of 4 one-hot vectors has entries of 1/4
        let raw = load(16, Pooling::Mean, false).embed("cat dog").unwrap();
        assert!(
            raw.iter().all(|x| *x == 0.0 || (*x - 0.25).abs() < 1e-6),
            "{raw:?}"
        );
        // subword pieces are tokens too: "cats" is "cat" + "##s"
        let pieces = load(16, Pooling::Mean, false).embed("cats").unwrap();
        assert!(
            (pieces[4] - 0.25).abs() < 1e-6 && (pieces[14] - 0.25).abs() < 1e-6,
            "{pieces:?}"
        );
    }

    #[test]
    fn problems_with_the_files_are_reported() {
        let load = |model: &str, tokenizer: Option<&str>, length| {
            Embedder::load(
                &fixture(model),
                tokenizer.map(fixture).as_deref(),
                Some(length),
                Pooling::Mean,
                true,
            )
            .err()
            .expect("an error")
        };
        assert!(load("missing.onnx", Some("tokenizer.json"), 16).contains("can't load the model"));
        assert!(load("model.onnx", Some("missing.json"), 16).contains("can't read the tokenizer"));
        // a tokenizer file that isn't one
        assert!(load("model.onnx", Some("model.onnx"), 16).contains("can't read the tokenizer"));
        assert!(load("model.onnx", Some("tokenizer.json"), 2).contains("at least 3"));
        assert!(load("model.onnx", None, 16).contains("needs a tokenizer"));
        assert!(Pooling::parse("max").is_err());
        assert_eq!(Pooling::parse(" CLS ").unwrap(), Pooling::Cls);
    }

    #[cfg(not(feature = "litert"))]
    #[test]
    fn tflite_models_need_the_litert_feature() {
        let err = Embedder::load(Path::new("model.tflite"), None, None, Pooling::Mean, true)
            .err()
            .expect("an error");
        assert!(err.contains("--features litert"), "{err}");
    }

    #[test]
    fn embedders_are_registered_by_name() {
        let name = "embedder-registry-test";
        assert!(get(name).is_none());
        register(name, load(16, Pooling::Mean, true));
        assert_eq!(get(name).unwrap().dimension(), 16);
        assert!(list().iter().any(|(n, _)| n == name));
        assert!(unregister(name));
        assert!(!unregister(name));
        assert!(get(name).is_none());
    }

    /// A zip archive of stored files, like the ones appended to MediaPipe models.
    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut directory = Vec::new();
        for (name, content) in files {
            let offset = data.len() as u32;
            let (size, name_length) = (
                (content.len() as u32).to_le_bytes(),
                (name.len() as u16).to_le_bytes(),
            );
            // local file header: signature, version, flags, method (0 = stored), time, date, crc,
            // compressed size, size, name length, extra length
            data.extend([
                0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]);
            data.extend(size);
            data.extend(size);
            data.extend(name_length);
            data.extend([0, 0]);
            data.extend(name.as_bytes());
            data.extend(*content);

            // central directory entry: signature, versions, flags, method, time, date, crc, sizes,
            // name length, extra length, comment length, disk, attributes, offset of the local header
            directory.extend([
                0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]);
            directory.extend(size);
            directory.extend(size);
            directory.extend(name_length);
            directory.extend([0u8; 12]);
            directory.extend(offset.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let directory_offset = data.len() as u32;
        data.extend(&directory);
        // end of central directory: signature, disk numbers, entries, directory size and offset, comment
        data.extend([0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        data.extend((files.len() as u16).to_le_bytes());
        data.extend((files.len() as u16).to_le_bytes());
        data.extend((directory.len() as u32).to_le_bytes());
        data.extend(directory_offset.to_le_bytes());
        data.extend([0, 0]);
        data
    }
    #[test]
    fn a_file_is_found_in_an_archive_attached_after_other_data() {
        let mut model = vec![7u8; 1000]; // the start of the file: not part of the archive
        model.extend(stored_zip(&[
            ("metadata.json", b"{}"),
            ("vocab.txt", b"[PAD]\n[UNK]\n"),
        ]));
        assert_eq!(
            attached_file(&model, "vocab.txt").unwrap(),
            b"[PAD]\n[UNK]\n"
        );
        assert_eq!(attached_file(&model, "metadata.json").unwrap(), b"{}");
        assert!(
            attached_file(&model, "other.txt")
                .unwrap_err()
                .contains("no other.txt")
        );
        assert!(
            attached_file(&[1, 2, 3], "vocab.txt")
                .unwrap_err()
                .contains("no attached archive")
        );
        assert!(
            attached_file(&[0u8; 500], "vocab.txt")
                .unwrap_err()
                .contains("no attached archive")
        );
    }

    #[test]
    fn a_tokenizer_made_from_a_vocabulary_matches_the_tokenizer_file() {
        let vocab = "[PAD]\n[UNK]\n[CLS]\n[SEP]\ncat\ndog\nsync\ndatabase\npeer\nreplicate\nblob\nimage\nquery\nvector\n##s\n##ing\n";
        let from_vocab = tokenizer_from_vocab(vocab).unwrap();
        let from_file = Tokenizer::from_file(fixture("tokenizer.json")).unwrap();
        for text in ["Cat dogs", "the replicating DATABASE", "peer", ""] {
            let a = from_vocab.encode(text, true).unwrap();
            let b = from_file.encode(text, true).unwrap();
            assert_eq!(a.get_ids(), b.get_ids(), "{text:?}");
        }
        // [CLS] cat ##s [SEP]
        assert_eq!(
            from_vocab.encode("cats", true).unwrap().get_ids(),
            [2, 4, 14, 3]
        );
        assert!(
            tokenizer_from_vocab("a\nb\n")
                .unwrap_err()
                .contains("no [CLS]")
        );
    }

    /// The MediaPipe BERT embedder (bert_embedder.tflite) run by LiteRT, when the file and the LiteRT
    /// library are there: CBLITE_TFLITE_EMBEDDER is the path of the model.
    #[cfg(feature = "litert")]
    #[test]
    fn the_mediapipe_bert_embedder_runs_with_litert() {
        let Ok(path) = std::env::var("CBLITE_TFLITE_EMBEDDER") else {
            eprintln!("SKIP: set CBLITE_TFLITE_EMBEDDER to the path of bert_embedder.tflite");
            return;
        };
        // the tokenizer comes from the model: no tokenizer file
        let embedder = Embedder::load(Path::new(&path), None, None, Pooling::Mean, true)
            .expect("the model loads");
        assert_eq!(embedder.runtime(), "litert");
        assert_eq!(embedder.max_length(), 128);
        assert_eq!(embedder.dimension(), 512);

        let query = embedder
            .embed("How do I keep two databases in sync?")
            .unwrap();
        assert!((dot(&query, &query) - 1.0).abs() < 1e-4, "unit length");
        // this model is anisotropic (unrelated sentences score high), so only the order is checked
        let related = embedder
            .embed("Syncing data between two databases")
            .unwrap();
        let unrelated = embedder.embed("The cat sat on the mat.").unwrap();
        let (related, unrelated) = (dot(&query, &related), dot(&query, &unrelated));
        assert!(
            related > unrelated,
            "related {related}, unrelated {unrelated}"
        );
        // a length that isn't the model's is refused
        let err = Embedder::load(Path::new(&path), None, Some(64), Pooling::Mean, true)
            .err()
            .expect("an error");
        assert!(err.contains("128"), "{err}");
    }

    /// IBM Granite embedding (granite-embedding-311m-r2_wi8fc.tflite) with LiteRT: CBLITE_TFLITE_GRANITE
    /// is the folder with the model and its tokenizer.json. The scores match TensorFlow Lite's.
    #[cfg(feature = "litert")]
    #[test]
    fn the_granite_embedder_runs_with_litert() {
        let Ok(dir) = std::env::var("CBLITE_TFLITE_GRANITE") else {
            eprintln!("SKIP: set CBLITE_TFLITE_GRANITE to the folder of the Granite model");
            return;
        };
        let dir = Path::new(&dir);
        let embedder = Embedder::load(
            &dir.join("granite-embedding-311m-r2_wi8fc.tflite"),
            Some(&dir.join("tokenizer.json")),
            None,
            Pooling::Mean,
            true,
        )
        .expect("the model loads");
        assert_eq!(embedder.runtime(), "litert");
        assert_eq!(embedder.max_length(), 512);
        assert_eq!(embedder.dimension(), 768);
        let query = embedder
            .embed("How do I keep two databases in sync?")
            .unwrap();
        let score = |text: &str| dot(&query, &embedder.embed(text).unwrap());
        let paraphrase = score("Syncing data between two databases");
        let unrelated = score("Boil the pasta in salted water.");
        // TensorFlow Lite gives 0.9698 and 0.7261
        assert!(
            (paraphrase - 0.9698).abs() < 0.01,
            "paraphrase {paraphrase}"
        );
        assert!((unrelated - 0.7261).abs() < 0.01, "unrelated {unrelated}");
    }

    /// EmbeddingGemma (the gemma.tflite of MediaPipe-TextEmbedder-EmbeddingGemma-300M): CBLITE_TFLITE_GEMMA
    /// is the folder with `x/gemma.tflite` and `tokenizer.json`. One input (the ids, the mask is in the model).
    #[cfg(feature = "litert")]
    #[test]
    fn the_embeddinggemma_embedder_runs_with_litert() {
        let Ok(dir) = std::env::var("CBLITE_TFLITE_GEMMA") else {
            eprintln!("SKIP: set CBLITE_TFLITE_GEMMA to the folder of the EmbeddingGemma model");
            return;
        };
        let dir = Path::new(&dir);
        let embedder = Embedder::load(
            &dir.join("x").join("gemma.tflite"),
            Some(&dir.join("tokenizer.json")),
            None,
            Pooling::Mean,
            true,
        )
        .expect("the model loads");
        assert_eq!(embedder.runtime(), "litert");
        assert_eq!(embedder.max_length(), 512);
        assert_eq!(embedder.dimension(), 768);
        let query = embedder
            .embed("task: search result | query: How do I keep two databases in sync?")
            .unwrap();
        let score = |text: &str| {
            dot(
                &query,
                &embedder
                    .embed(&format!("title: none | text: {text}"))
                    .unwrap(),
            )
        };
        let paraphrase = score("Syncing data between two databases");
        let unrelated = score("Boil the pasta in salted water.");
        // TensorFlow Lite gives 0.7504 and 0.0233
        assert!(
            (paraphrase - 0.7504).abs() < 0.01,
            "paraphrase {paraphrase}"
        );
        assert!((unrelated - 0.0233).abs() < 0.01, "unrelated {unrelated}");
    }
}
