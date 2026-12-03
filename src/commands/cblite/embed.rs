//! `cbl embedder register|list|unregister` and `cbl embed`: text embeddings from a local ONNX model.

use crate::CouchbaseLitePlugin;
use crate::embedder::{self, Embedder, Pooling};
use couchbase_lite::{
    Dict, MutableArray, MutableDict, PredictiveModel, register_predictive_model,
    unregister_predictive_model,
};
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{
    Category, Example, LabeledError, PipelineData, Signature, Span, SyntaxShape, Type, Value,
    record,
};
use std::sync::Arc;

/// An embedder as a model for `PREDICTION(name, {"text": ...}).embedding`.
struct EmbedderModel(Arc<Embedder>);

impl PredictiveModel for EmbedderModel {
    fn predict(&self, input: Dict) -> Option<MutableDict> {
        let vector = self.0.embed(input.get("text").as_string()?).ok()?;
        let mut array = MutableArray::new();
        for x in vector {
            array.append().put_f64(f64::from(x));
        }
        let mut out = MutableDict::new();
        out.at("embedding").put_value(&array);
        Some(out)
    }
}

fn vector_value(vector: &[f32], span: Span) -> Value {
    Value::list(
        vector
            .iter()
            .map(|x| Value::float(f64::from(*x), span))
            .collect(),
        span,
    )
}

fn describe(name: &str, embedder: &Embedder, span: Span) -> Value {
    Value::record(
        record! {
            "name" => Value::string(name, span),
            "runtime" => Value::string(embedder.runtime(), span),
            "dimension" => Value::int(embedder.dimension() as i64, span),
            "max_length" => Value::int(embedder.max_length() as i64, span),
            "pooling" => Value::string(embedder.pooling().name(), span),
            "normalized" => Value::bool(embedder.normalizes(), span),
            "model" => Value::string(embedder.model_path.clone(), span),
        },
        span,
    )
}

// ── cbl embedder register ─────────────────────────────────────────────────────

pub struct CblEmbedderRegister;

impl PluginCommand for CblEmbedderRegister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl embedder register"
    }

    fn description(&self) -> &str {
        "Load a local text embedding model (ONNX or LiteRT) and its tokenizer"
    }

    fn extra_description(&self) -> &str {
        "Works with sentence-embedding models such as all-MiniLM-L6-v2 (the ONNX export and its \
tokenizer.json): the model takes input_ids and attention_mask (and token_type_ids), and gives \
either one vector per token, which is pooled, or one vector per text. The embedder is then used by \
`cbl embed`, and in queries as PREDICTION(<name>, {\"text\": ...}).embedding."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Name to refer to the embedder by")
            .named("model", SyntaxShape::String, "Path to the ONNX model file", None)
            .named("tokenizer", SyntaxShape::String, "Path to the model's tokenizer.json (optional for a .tflite model that carries its vocabulary, such as the MediaPipe BERT embedder)", None)
            .named("max-length", SyntaxShape::Int, "Most tokens of a text, longer texts are cut (default: 128; a .tflite model fixes it)", None)
            .named("pooling", SyntaxShape::String, "How token vectors become one: mean (default) or cls", None)
            .switch("no-normalize", "Don't scale vectors to unit length", None)
            .input_output_types(vec![(Type::Nothing, Type::record())])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl embedder register minilm --model ./model.onnx --tokenizer ./tokenizer.json",
                description: "Load all-MiniLM-L6-v2 (ONNX) as `minilm`",
                result: None,
            },
            Example {
                example: "cbl embedder register bert --model ./bert_embedder.tflite",
                description: "Load the MediaPipe BERT embedder (LiteRT, needs a plugin built with --features litert); it carries its own vocabulary",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name: String = call.req(0)?;
        let need = |flag: &str| -> Result<String, LabeledError> {
            call.get_flag::<String>(flag)?.ok_or_else(|| {
                LabeledError::new(format!("--{flag} is required"))
                    .with_label(format!("give the path of the {flag} file"), call.head)
            })
        };
        let model = need("model")?;
        let tokenizer = call.get_flag::<String>("tokenizer")?;
        let max_length = call
            .get_flag::<i64>("max-length")?
            .map(|n| {
                usize::try_from(n).map_err(|_| {
                    LabeledError::new("Invalid --max-length")
                        .with_label("must be a positive number", call.head)
                })
            })
            .transpose()?;
        let pooling = Pooling::parse(
            &call
                .get_flag::<String>("pooling")?
                .unwrap_or_else(|| "mean".into()),
        )
        .map_err(|e| LabeledError::new("Invalid --pooling").with_label(e, call.head))?;
        let embedder = Embedder::load(
            std::path::Path::new(&model),
            tokenizer.as_deref().map(std::path::Path::new),
            max_length,
            pooling,
            !call.has_flag("no-normalize")?,
        )
        .map_err(|e| LabeledError::new("Failed to load the embedder").with_label(e, call.head))?;

        if embedder::get(&name).is_some() {
            unregister_predictive_model(&name);
        }
        let embedder = embedder::register(&name, embedder);
        register_predictive_model(&name, EmbedderModel(Arc::clone(&embedder)));
        Ok(PipelineData::Value(
            describe(&name, &embedder, call.head),
            None,
        ))
    }
}

// ── cbl embedder list / unregister ────────────────────────────────────────────

pub struct CblEmbedderList;

impl PluginCommand for CblEmbedderList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl embedder list"
    }

    fn description(&self) -> &str {
        "List the loaded text embedders"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .input_output_types(vec![(Type::Nothing, Type::table())])
            .category(Category::Database)
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let rows = embedder::list()
            .iter()
            .map(|(name, e)| describe(name, e, call.head))
            .collect();
        Ok(PipelineData::Value(Value::list(rows, call.head), None))
    }
}

pub struct CblEmbedderUnregister;

impl PluginCommand for CblEmbedderUnregister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl embedder unregister"
    }

    fn description(&self) -> &str {
        "Unload a text embedder"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "The embedder to unload")
            .input_output_types(vec![(Type::Nothing, Type::String)])
            .category(Category::Database)
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name: String = call.req(0)?;
        if !embedder::unregister(&name) {
            return Err(LabeledError::new(format!("No embedder named '{name}'"))
                .with_label("see `cbl embedder list`", call.head));
        }
        unregister_predictive_model(&name);
        Ok(PipelineData::Value(
            Value::string(format!("Unregistered embedder '{name}'"), call.head),
            None,
        ))
    }
}

// ── cbl embed ─────────────────────────────────────────────────────────────────

pub struct CblEmbed;

impl PluginCommand for CblEmbed {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl embed"
    }

    fn description(&self) -> &str {
        "Turn text into a vector with a local embedding model"
    }

    fn extra_description(&self) -> &str {
        "Give one text (as the argument, or piped in) to get one vector, or a list of texts to get \
a list of vectors. The vectors can be stored in documents, searched with `cbl vector search`, or \
fed to a lazy vector index with `cbl vector index update`."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .optional("text", SyntaxShape::String, "The text to embed")
            .named(
                "model",
                SyntaxShape::String,
                "The embedder to use (default: the only one loaded)",
                Some('m'),
            )
            .input_output_types(vec![
                (Type::Nothing, Type::List(Box::new(Type::Float))),
                (Type::String, Type::List(Box::new(Type::Float))),
                (
                    Type::List(Box::new(Type::String)),
                    Type::List(Box::new(Type::List(Box::new(Type::Float)))),
                ),
            ])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl embed 'How do I sync two databases?' --model minilm",
                description: "A 384-number vector for a sentence (with all-MiniLM-L6-v2)",
                result: None,
            },
            Example {
                example: "['first text', 'second text'] | cbl embed --model minilm",
                description: "One vector per text",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;
        let embedder = match call.get_flag::<String>("model")? {
            Some(name) => embedder::get(&name).ok_or_else(|| {
                LabeledError::new(format!("No embedder named '{name}'"))
                    .with_label("load one with `cbl embedder register`", span)
            })?,
            None => {
                let mut all = embedder::list();
                match all.len() {
                    1 => all.remove(0).1,
                    0 => {
                        return Err(LabeledError::new("No embedder loaded")
                            .with_label("load one with `cbl embedder register`", span));
                    }
                    _ => {
                        return Err(LabeledError::new("Several embedders are loaded")
                            .with_label("choose one with --model", span));
                    }
                }
            }
        };
        let embed = |text: &str| -> Result<Value, LabeledError> {
            embedder
                .embed(text)
                .map(|v| vector_value(&v, span))
                .map_err(|e| LabeledError::new("Failed to embed the text").with_label(e, span))
        };

        if let Some(text) = call.opt::<String>(0)? {
            return Ok(PipelineData::Value(embed(&text)?, None));
        }
        match input.into_value(span)? {
            Value::String { val, .. } => Ok(PipelineData::Value(embed(&val)?, None)),
            Value::List { vals, .. } => {
                let mut vectors = Vec::with_capacity(vals.len());
                for item in &vals {
                    let text = item.as_str().map_err(|_| {
                        LabeledError::new("Expected a list of strings")
                            .with_label(format!("found {}", item.get_type()), item.span())
                    })?;
                    vectors.push(embed(text)?);
                }
                Ok(PipelineData::Value(Value::list(vectors, span), None))
            }
            other => Err(LabeledError::new("Nothing to embed").with_label(
                format!(
                    "give a text as the argument or in the pipeline, not {}",
                    other.get_type()
                ),
                span,
            )),
        }
    }
}
