//! Model files, ONNX or LiteRT (`.tflite`): what they take and give (`cbl model info`), and the models
//! behind `PREDICTION()` and `cbl prediction run`, which take a list of numbers and give a list of
//! numbers.
//!
//! ONNX models run with tract. `.tflite` models run with LiteRT, which needs the `litert` cargo feature
//! and the LiteRT library next to the plugin.

use std::path::Path;
use std::sync::Arc;

// ── What a model takes and gives ──────────────────────────────────────────────

pub struct TensorInfo {
    pub name: String,
    /// `float32`, `int64`...; `?` when the model doesn't say.
    pub dtype: String,
    /// The dimensions: numbers, `-1` or a name for a dimension that varies (batch, sequence...).
    pub shape: Vec<String>,
}

pub struct SignatureInfo {
    pub name: String,
    pub inputs: Vec<TensorInfo>,
    pub outputs: Vec<TensorInfo>,
}

pub struct ModelInfo {
    pub format: &'static str,
    /// What runs it in the plugin.
    pub runtime: &'static str,
    /// An ONNX model has one; a `.tflite` model has one or several (`embed_64`, `embed_512`...).
    pub signatures: Vec<SignatureInfo>,
}

/// The kind of model a file is, from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Onnx,
    Tflite,
}

pub fn format_of(path: &Path) -> Result<Format, String> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("onnx") => Ok(Format::Onnx),
        Some("tflite") => Ok(Format::Tflite),
        _ => Err("expected a .onnx or .tflite model".into()),
    }
}

#[cfg(not(feature = "litert"))]
const NO_LITERT: &str =
    "this build of the plugin can't run .tflite models: build it with --features litert";

pub fn inspect(path: &Path) -> Result<ModelInfo, String> {
    if !path.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    match format_of(path)? {
        Format::Onnx => onnx_info(path),
        Format::Tflite => tflite_info(path),
    }
}

fn onnx_dtype(name: &str) -> String {
    match name {
        "F16" => "float16",
        "F32" => "float32",
        "F64" => "float64",
        "I8" => "int8",
        "I16" => "int16",
        "I32" => "int32",
        "I64" => "int64",
        "U8" => "uint8",
        "U16" => "uint16",
        "U32" => "uint32",
        "U64" => "uint64",
        "Bool" => "bool",
        other => return other.to_ascii_lowercase(),
    }
    .to_string()
}

fn onnx_info(path: &Path) -> Result<ModelInfo, String> {
    use tract_onnx::prelude::*;
    use tract_onnx::tract_hir::infer::Factoid;
    let graph = tract_onnx::onnx()
        .model_for_path(path)
        .map_err(|e| format!("can't load the model: {e}"))?;
    let describe = |outlets: &[OutletId]| -> Result<Vec<TensorInfo>, String> {
        outlets
            .iter()
            .map(|outlet| {
                let fact = graph.outlet_fact(*outlet).map_err(|e| e.to_string())?;
                Ok(TensorInfo {
                    name: graph.node(outlet.node).name.clone(),
                    dtype: fact
                        .datum_type
                        .concretize()
                        .map(|d| onnx_dtype(&format!("{d:?}")))
                        .unwrap_or_else(|| "?".into()),
                    shape: fact
                        .shape
                        .concretize()
                        .map(|dims| dims.iter().map(|d| d.to_string()).collect())
                        .unwrap_or_else(|| vec!["?".into()]),
                })
            })
            .collect()
    };
    let mut inputs = describe(graph.input_outlets().map_err(|e| e.to_string())?)?;
    let mut outputs = describe(graph.output_outlets().map_err(|e| e.to_string())?)?;
    // the types and shapes of the outputs come from the analysis of the whole graph, when it works
    if let Ok(typed) = graph.clone().into_typed() {
        let facts = |outlets: &[OutletId]| -> Vec<(String, Vec<String>)> {
            outlets
                .iter()
                .filter_map(|o| typed.outlet_fact(*o).ok())
                .map(|f| {
                    (
                        onnx_dtype(&format!("{:?}", f.datum_type)),
                        f.shape.iter().map(|d| d.to_string()).collect(),
                    )
                })
                .collect()
        };
        for (list, outlets) in [
            (&mut inputs, typed.input_outlets()),
            (&mut outputs, typed.output_outlets()),
        ] {
            if let Ok(outlets) = outlets {
                let found = facts(outlets);
                if found.len() == list.len() {
                    for (tensor, (dtype, shape)) in list.iter_mut().zip(found) {
                        tensor.dtype = dtype;
                        tensor.shape = shape;
                    }
                }
            }
        }
    }
    Ok(ModelInfo {
        format: "onnx",
        runtime: "tract",
        signatures: vec![SignatureInfo {
            name: "main".into(),
            inputs,
            outputs,
        }],
    })
}

#[cfg(not(feature = "litert"))]
fn tflite_info(_path: &Path) -> Result<ModelInfo, String> {
    Err(NO_LITERT.into())
}

/// The names of a signature (the key, the inputs, the outputs), with the C API: the safe wrapper
/// doesn't give them.
#[cfg(feature = "litert")]
struct RawSignature {
    key: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
}

/// The names of the inputs and outputs of every signature of a model.
#[cfg(feature = "litert")]
fn raw_signatures(path: &Path) -> Result<Vec<RawSignature>, String> {
    use litert_sys as sys;
    use std::ffi::{CStr, CString};

    let path = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let mut model: sys::LiteRtModel = std::ptr::null_mut();
    let mut found = Vec::new();
    let mut status;
    // SAFETY: the strings and the signatures belong to the model, which is destroyed at the end
    unsafe {
        let text = |p: *const std::os::raw::c_char| {
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        status = sys::LiteRtCreateModelFromFile(path.as_ptr(), &mut model);
        let mut count: sys::LiteRtParamIndex = 0;
        if status == 0 {
            status = sys::LiteRtGetNumModelSignatures(model, &mut count);
        }
        'signatures: for s in 0..count {
            let mut signature: sys::LiteRtSignature = std::ptr::null_mut();
            status = sys::LiteRtGetModelSignature(model, s, &mut signature);
            if status != 0 {
                break;
            }
            let mut key: *const std::os::raw::c_char = std::ptr::null();
            status = sys::LiteRtGetSignatureKey(signature, &mut key);
            if status != 0 {
                break;
            }
            let mut names = [Vec::new(), Vec::new()];
            for (which, names) in names.iter_mut().enumerate() {
                let mut n: sys::LiteRtParamIndex = 0;
                status = if which == 0 {
                    sys::LiteRtGetNumSignatureInputs(signature, &mut n)
                } else {
                    sys::LiteRtGetNumSignatureOutputs(signature, &mut n)
                };
                for i in 0..n {
                    if status != 0 {
                        break 'signatures;
                    }
                    let mut name: *const std::os::raw::c_char = std::ptr::null();
                    status = if which == 0 {
                        sys::LiteRtGetSignatureInputName(signature, i, &mut name)
                    } else {
                        sys::LiteRtGetSignatureOutputName(signature, i, &mut name)
                    };
                    names.push(text(name));
                }
            }
            let [inputs, outputs] = names;
            found.push(RawSignature {
                key: text(key),
                inputs,
                outputs,
            });
        }
        if !model.is_null() {
            sys::LiteRtDestroyModel(model);
        }
    }
    if status != 0 {
        return Err(format!("can't read the model (status {status})"));
    }
    Ok(found)
}

#[cfg(feature = "litert")]
fn tflite_info(path: &Path) -> Result<ModelInfo, String> {
    let fail = |what: &'static str| move |e: litert::Error| format!("{what}: {e}");
    let _ = litert::set_global_log_severity(litert::LogSeverity::Error);
    let model = litert::Model::from_file(path).map_err(fail("can't load the model"))?;
    let raw = raw_signatures(path)?;
    let tensor = |name: &String, shape: litert::TensorShape| TensorInfo {
        name: name.clone(),
        dtype: format!("{:?}", shape.element_type).to_ascii_lowercase(),
        shape: shape.dims.iter().map(|d| d.to_string()).collect(),
    };
    let mut signatures = Vec::new();
    for (i, names) in raw.iter().enumerate() {
        let signature = model.signature(i).map_err(fail("can't read the model"))?;
        let mut inputs = Vec::new();
        for (j, name) in names.inputs.iter().enumerate() {
            inputs.push(tensor(
                name,
                signature
                    .input_shape(j)
                    .map_err(fail("can't read the model"))?,
            ));
        }
        let mut outputs = Vec::new();
        for (j, name) in names.outputs.iter().enumerate() {
            outputs.push(tensor(
                name,
                signature
                    .output_shape(j)
                    .map_err(fail("can't read the model"))?,
            ));
        }
        signatures.push(SignatureInfo {
            name: names.key.clone(),
            inputs,
            outputs,
        });
    }
    Ok(ModelInfo {
        format: "tflite",
        runtime: "litert",
        signatures,
    })
}

// ── A model that takes numbers and gives numbers ──────────────────────────────

/// A model with one input, a list of numbers, and a list of numbers as its (first) output.
pub trait Inference: Send + Sync {
    fn runtime(&self) -> &'static str;
    fn infer(&self, input: &[f32]) -> Result<Vec<f32>, String>;
}

/// Loads an ONNX or `.tflite` model by its extension.
pub fn load_inference(path: &Path) -> Result<Arc<dyn Inference>, String> {
    if !path.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    match format_of(path)? {
        Format::Onnx => Ok(Arc::new(OnnxInference::load(path)?)),
        Format::Tflite => load_tflite(path),
    }
}

struct OnnxInference {
    plan: tract_onnx::prelude::TypedRunnableModel<tract_onnx::prelude::TypedModel>,
}

impl OnnxInference {
    fn load(path: &Path) -> Result<Self, String> {
        use tract_onnx::prelude::*;
        let plan = tract_onnx::onnx()
            .model_for_path(path)
            .map_err(|e| format!("can't load the model: {e}"))?
            .into_optimized()
            .map_err(|e| format!("can't optimise the model: {e}"))?
            .into_runnable()
            .map_err(|e| format!("can't compile the model: {e}"))?;
        Ok(Self { plan })
    }
}

impl Inference for OnnxInference {
    fn runtime(&self) -> &'static str {
        "tract"
    }

    fn infer(&self, input: &[f32]) -> Result<Vec<f32>, String> {
        use tract_onnx::prelude::*;
        if input.is_empty() {
            return Err("no numbers to run the model on".into());
        }
        // shape [1, N]
        let tensor = tract_ndarray::Array2::from_shape_vec((1, input.len()), input.to_vec())
            .map_err(|e| e.to_string())?
            .into_tensor()
            .into_tvalue();
        let outputs = self
            .plan
            .run(tvec![tensor])
            .map_err(|e| format!("the model failed: {e}"))?;
        let output = outputs
            .into_iter()
            .next()
            .ok_or("the model gave nothing")?
            .into_tensor();
        let values = output
            .to_array_view::<f32>()
            .map_err(|_| "the model's first output isn't float32".to_string())?;
        Ok(values.iter().copied().collect())
    }
}

#[cfg(not(feature = "litert"))]
fn load_tflite(_path: &Path) -> Result<Arc<dyn Inference>, String> {
    Err(NO_LITERT.into())
}

#[cfg(feature = "litert")]
fn load_tflite(path: &Path) -> Result<Arc<dyn Inference>, String> {
    Ok(Arc::new(LitertInference::load(path)?))
}

/// A `.tflite` model with one float32 input and a float32 first output, run by LiteRT (first signature).
#[cfg(feature = "litert")]
struct LitertInference {
    env: litert::Environment,
    compiled: std::sync::Mutex<litert::CompiledModel>,
    input: litert::TensorShape,
    outputs: Vec<litert::TensorShape>,
    /// How many numbers the input holds.
    size: usize,
}

#[cfg(feature = "litert")]
impl LitertInference {
    fn load(path: &Path) -> Result<Self, String> {
        use litert::{CompilationOptions, CompiledModel, ElementType, Environment, Model};
        let fail = |what: &'static str| move |e: litert::Error| format!("{what}: {e}");

        let _ = litert::set_global_log_severity(litert::LogSeverity::Error);
        let model = Model::from_file(path).map_err(fail("can't load the model"))?;
        let signature = model.signature(0).map_err(fail("can't read the model"))?;
        let inputs = signature
            .input_count()
            .map_err(fail("can't read the model"))?;
        if inputs != 1 {
            return Err(format!(
                "the model has {inputs} inputs: expected one (a list of numbers)"
            ));
        }
        let input = signature
            .input_shape(0)
            .map_err(fail("can't read the model"))?;
        if input.element_type != ElementType::Float32 || input.dims.iter().any(|d| *d <= 0) {
            return Err(format!(
                "the input is {:?} {:?}: expected float32 with fixed dimensions",
                input.element_type, input.dims
            ));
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
        match outputs.first() {
            Some(first) if first.element_type == ElementType::Float32 => {}
            _ => return Err("the model's first output isn't float32".into()),
        }
        let size = input.dims.iter().map(|d| *d as usize).product();
        let compiled = CompiledModel::new(
            Environment::new().map_err(fail("can't start LiteRT"))?,
            model,
            &CompilationOptions::new().map_err(fail("can't start LiteRT"))?,
        )
        .map_err(fail("can't compile the model"))?;
        Ok(Self {
            env: Environment::new().map_err(fail("can't start LiteRT"))?,
            compiled: std::sync::Mutex::new(compiled),
            input,
            outputs,
            size,
        })
    }
}

#[cfg(feature = "litert")]
impl Inference for LitertInference {
    fn runtime(&self) -> &'static str {
        "litert"
    }

    fn infer(&self, input: &[f32]) -> Result<Vec<f32>, String> {
        use litert::TensorBuffer;
        let fail = |e: litert::Error| e.to_string();
        if input.len() != self.size {
            return Err(format!(
                "the model takes {} numbers (shape {:?}), not {}",
                self.size,
                self.input.dims,
                input.len()
            ));
        }
        let mut buffer = TensorBuffer::managed_host(&self.env, &self.input).map_err(fail)?;
        buffer
            .lock_for_write::<f32>()
            .map_err(fail)?
            .copy_from_slice(input);
        let mut outputs = Vec::new();
        for shape in &self.outputs {
            outputs.push(TensorBuffer::managed_host(&self.env, shape).map_err(fail)?);
        }
        self.compiled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .run(&mut [buffer], &mut outputs)
            .map_err(|e| format!("the model failed: {e}"))?;
        let values = outputs[0].lock_for_read::<f32>().map_err(fail)?.to_vec();
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn example(file: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join("02-prediction")
            .join(file)
    }

    #[test]
    fn the_format_comes_from_the_extension() {
        assert_eq!(format_of(Path::new("a.onnx")), Ok(Format::Onnx));
        assert_eq!(format_of(Path::new("A.TFLITE")), Ok(Format::Tflite));
        assert!(format_of(Path::new("model.bin")).is_err());
        assert!(inspect(Path::new("no-such.onnx")).is_err());
    }

    #[test]
    fn an_onnx_model_says_what_it_takes_and_gives() {
        let info = inspect(&example("model.onnx")).unwrap();
        assert_eq!((info.format, info.runtime), ("onnx", "tract"));
        let signature = &info.signatures[0];
        assert_eq!(signature.inputs[0].name, "input");
        assert_eq!(signature.inputs[0].dtype, "float32");
        assert_eq!(signature.inputs[0].shape, ["1", "3"]);
        assert_eq!(signature.outputs[0].dtype, "float32");
        assert_eq!(signature.outputs[0].shape, ["1", "1"]);
    }

    #[test]
    fn an_onnx_model_runs_on_a_list_of_numbers() {
        let model = load_inference(&example("model.onnx")).unwrap();
        assert_eq!(model.runtime(), "tract");
        // sigmoid(5 * 0.05 + 6 * 0.35 + 1 * 1.2 - 3.0)
        let out = model.infer(&[5.0, 6.0, 1.0]).unwrap();
        assert!((out[0] - 0.634_135_6).abs() < 1e-5, "{out:?}");
        assert!(model.infer(&[]).is_err());
    }

    #[cfg(not(feature = "litert"))]
    #[test]
    fn tflite_models_need_the_litert_feature() {
        let err = inspect(&example("model.tflite")).err().unwrap();
        assert!(err.contains("--features litert"), "{err}");
        assert!(load_inference(&example("model.tflite")).is_err());
    }

    #[cfg(feature = "litert")]
    #[test]
    fn a_tflite_model_says_what_it_takes_and_gives() {
        let info = inspect(&example("model.tflite")).unwrap();
        assert_eq!((info.format, info.runtime), ("tflite", "litert"));
        let signature = &info.signatures[0];
        assert_eq!(signature.name, "serving_default");
        assert_eq!(signature.inputs[0].dtype, "float32");
        assert_eq!(signature.inputs[0].shape, ["1", "3"]);
        assert_eq!(signature.outputs[0].shape, ["1", "1"]);
    }

    /// The .tflite twin of the ONNX model (make_tflite.py) gives the same numbers.
    #[cfg(feature = "litert")]
    #[test]
    fn a_tflite_model_runs_like_its_onnx_twin() {
        let tflite = load_inference(&example("model.tflite")).unwrap();
        let onnx = load_inference(&example("model.onnx")).unwrap();
        assert_eq!(tflite.runtime(), "litert");
        for input in [[5.0, 6.0, 1.0], [0.0, 0.0, 0.0], [30.0, 1.0, 0.0]] {
            let (a, b) = (tflite.infer(&input).unwrap(), onnx.infer(&input).unwrap());
            assert!((a[0] - b[0]).abs() < 1e-5, "{input:?}: {a:?} vs {b:?}");
        }
        // a list of the wrong size is refused, with the right size in the message
        let err = tflite.infer(&[1.0, 2.0]).err().unwrap();
        assert!(err.contains('3'), "{err}");
    }
}
