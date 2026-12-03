use crate::CouchbaseLitePlugin;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{
    Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Type, Value, record,
};

#[cfg(feature = "enterprise")]
use crate::model_io::{self, Format, Inference};
#[cfg(feature = "enterprise")]
use couchbase_lite::{
    Dict, MutableDict, PredictiveModel, register_predictive_model, unregister_predictive_model,
};
#[cfg(feature = "enterprise")]
use std::collections::HashMap;
#[cfg(feature = "enterprise")]
use std::sync::{Arc, Mutex, OnceLock};

// ── The models ────────────────────────────────────────────────────────────────

/// Gives `{score: 1.0}` for every input. Used when no model path is provided.
#[cfg(feature = "enterprise")]
struct FixedScoreModel;

#[cfg(feature = "enterprise")]
impl PredictiveModel for FixedScoreModel {
    fn predict(&self, _input: Dict) -> Option<MutableDict> {
        let mut out = MutableDict::new();
        out.at("score").put_f64(1.0);
        Some(out)
    }
}

#[cfg(feature = "enterprise")]
struct Stub;

#[cfg(feature = "enterprise")]
impl Inference for Stub {
    fn runtime(&self) -> &'static str {
        "stub"
    }

    fn infer(&self, _input: &[f32]) -> Result<Vec<f32>, String> {
        Ok(vec![1.0])
    }
}

/// A registered model, ONNX (run with tract) or `.tflite` (run with LiteRT).
///
/// Input convention: the input dict of `PREDICTION()` must contain a key matching `input_name`
/// (default: `"input"`) whose value is an array of floats: it becomes the model's input tensor (shape
/// [1, N] for ONNX, the model's own shape for `.tflite`).
///
/// Output convention: the model's first output tensor is flattened and returned as `output_name`
/// (default: `"output"`). The first element is also exposed as `"score"` for `PREDICTION().score`.
#[cfg(feature = "enterprise")]
struct Registered {
    model: Arc<dyn Inference>,
    input_name: String,
    output_name: String,
}

#[cfg(feature = "enterprise")]
impl Registered {
    fn run(&self, input: &[f32]) -> Result<Vec<f64>, String> {
        Ok(self
            .model
            .infer(input)?
            .into_iter()
            .map(f64::from)
            .collect())
    }
}

/// What `register_predictive_model` is given: it shares the model with the registry below.
#[cfg(feature = "enterprise")]
struct Handle(Arc<Registered>);

#[cfg(feature = "enterprise")]
impl PredictiveModel for Handle {
    fn predict(&self, input: Dict) -> Option<MutableDict> {
        // Extract the input vector straight from the Fleece dict.
        // Lists are native arrays; documents written by older versions of the plugin stored them
        // as JSON text, so fall back to parsing a string value.
        let field = input.get(&self.0.input_name);
        let floats: Vec<f32> = match field.get_type() {
            couchbase_lite::ValueType::Array => field
                .as_array()
                .iter()
                .filter_map(|v| v.as_f64().map(|f| f as f32))
                .collect(),
            couchbase_lite::ValueType::String => {
                let inner: serde_json::Value = serde_json::from_str(field.as_string()?).ok()?;
                inner
                    .as_array()?
                    .iter()
                    .filter_map(|v| v.as_f64().map(|f| f as f32))
                    .collect()
            }
            _ => return None,
        };
        if floats.is_empty() {
            return None;
        }
        let output = self.0.run(&floats).ok()?;

        let mut out = MutableDict::new();
        // (Fleece MutableDict doesn't support arrays directly, so encode as JSON string)
        let output_json = serde_json::to_string(&output).unwrap_or_default();
        out.at(&self.0.output_name).put_string(&output_json);
        // the first element as "score", for PREDICTION().score
        if let Some(&first) = output.first() {
            out.at("score").put_f64(first);
        }
        Some(out)
    }
}

/// The registered models by name, for `cbl prediction run`.
#[cfg(feature = "enterprise")]
fn registry() -> &'static Mutex<HashMap<String, Arc<Registered>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<Registered>>>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

#[cfg(feature = "enterprise")]
fn lock_registry() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Registered>>> {
    registry().lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(feature = "enterprise"))]
fn not_enterprise(span: nu_protocol::Span) -> LabeledError {
    LabeledError::new("Predictive queries require the enterprise feature flag")
        .with_label("enterprise feature not enabled", span)
}

// ── cbl prediction register ───────────────────────────────────────────────────

pub struct CblPredictionRegister;

impl PluginCommand for CblPredictionRegister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl prediction register"
    }

    fn description(&self) -> &str {
        "Register a predictive model (ONNX or LiteRT) for use in PREDICTION() queries"
    }

    fn extra_description(&self) -> &str {
        "The model takes one input, a list of numbers (the field `input` of the PREDICTION() input \
dictionary), and gives a list of numbers (the field `output`; the first one is also `score`). \
ONNX models run on the CPU with tract; .tflite models run with LiteRT and need a plugin built with \
`--features litert`. `cbl model info` tells what a model file takes and gives, and \
`cbl prediction run` calls a registered model from the pipeline."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .description(self.description())
            .required(
                "name",
                SyntaxShape::String,
                "Model name used in PREDICTION() expressions",
            )
            .named(
                "onnx",
                SyntaxShape::String,
                "Path to an ONNX model file",
                None,
            )
            .named(
                "tflite",
                SyntaxShape::String,
                "Path to a LiteRT (.tflite) model file",
                None,
            )
            .named(
                "input-field",
                SyntaxShape::String,
                "Input dict key containing the float array (default: input)",
                None,
            )
            .named(
                "output-field",
                SyntaxShape::String,
                "Output dict key for the result array (default: output)",
                None,
            )
            .input_output_types(vec![(Type::Nothing, Type::String)])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                description: "Register a stub model (always returns {score: 1.0})",
                example: "cbl prediction register sentiment",
                result: None,
            },
            Example {
                description: "Register an ONNX model",
                example: "cbl prediction register classifier --onnx ./model.onnx",
                result: None,
            },
            Example {
                description: "Register a LiteRT model (a plugin built with --features litert)",
                example: "cbl prediction register classifier --tflite ./model.tflite",
                result: None,
            },
            Example {
                description: "Register an ONNX model with custom field names",
                example: "cbl prediction register embed --onnx ./embed.onnx --input-field vector --output-field embedding",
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
        let span = call.head;

        #[cfg(feature = "enterprise")]
        {
            let name: String = call.req(0)?;
            let input_field = call
                .get_flag::<String>("input-field")?
                .unwrap_or_else(|| "input".into());
            let output_field = call
                .get_flag::<String>("output-field")?
                .unwrap_or_else(|| "output".into());
            let onnx: Option<String> = call.get_flag("onnx")?;
            let tflite: Option<String> = call.get_flag("tflite")?;

            let chosen = match (onnx, tflite) {
                (Some(_), Some(_)) => {
                    return Err(LabeledError::new("Give --onnx or --tflite, not both")
                        .with_label("one model per name", span));
                }
                (Some(path), None) => Some((path, Format::Onnx, "--onnx")),
                (None, Some(path)) => Some((path, Format::Tflite, "--tflite")),
                (None, None) => None,
            };

            let registered = match chosen {
                Some((path, expected, flag)) => {
                    let path = std::path::Path::new(&path);
                    if model_io::format_of(path).ok() != Some(expected) {
                        return Err(LabeledError::new(format!(
                            "{flag} expects a {} file",
                            match expected {
                                Format::Onnx => ".onnx",
                                Format::Tflite => ".tflite",
                            }
                        ))
                        .with_label(path.display().to_string(), span));
                    }
                    let model = model_io::load_inference(path).map_err(|e| {
                        LabeledError::new("Failed to load the model").with_label(e, span)
                    })?;
                    Arc::new(Registered {
                        model,
                        input_name: input_field,
                        output_name: output_field,
                    })
                }
                None => Arc::new(Registered {
                    model: Arc::new(Stub),
                    input_name: input_field,
                    output_name: output_field,
                }),
            };

            // register under the name: replace an earlier model of the same name
            if lock_registry()
                .insert(name.clone(), Arc::clone(&registered))
                .is_some()
            {
                unregister_predictive_model(&name);
            }
            if registered.model.runtime() == "stub" {
                register_predictive_model(&name, FixedScoreModel);
            } else {
                register_predictive_model(&name, Handle(registered));
            }

            return Ok(PipelineData::Value(
                Value::string(format!("Registered predictive model '{name}'"), span),
                None,
            ));
        }

        #[cfg(not(feature = "enterprise"))]
        {
            let _name: String = call.req(0)?;
            Err(not_enterprise(span))
        }
    }
}

// ── cbl prediction unregister ─────────────────────────────────────────────────

pub struct CblPredictionUnregister;

impl PluginCommand for CblPredictionUnregister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl prediction unregister"
    }
    fn description(&self) -> &str {
        "Unregister a previously registered predictive model"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .description(self.description())
            .required("name", SyntaxShape::String, "Model name to unregister")
            .input_output_types(vec![(Type::Nothing, Type::String)])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            description: "Unregister the 'sentiment' model",
            example: "cbl prediction unregister sentiment",
            result: None,
        }]
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;

        #[cfg(feature = "enterprise")]
        {
            let name: String = call.req(0)?;
            lock_registry().remove(&name);
            unregister_predictive_model(&name);
            return Ok(PipelineData::Value(
                Value::string(format!("Unregistered predictive model '{name}'"), span),
                None,
            ));
        }

        #[cfg(not(feature = "enterprise"))]
        {
            let _name: String = call.req(0)?;
            Err(not_enterprise(span))
        }
    }
}

// ── cbl prediction run ────────────────────────────────────────────────────────

pub struct CblPredictionRun;

impl PluginCommand for CblPredictionRun {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl prediction run"
    }

    fn description(&self) -> &str {
        "Run a registered predictive model on a list of numbers, without a query"
    }

    fn extra_description(&self) -> &str {
        "Gives {output: [...], score, runtime}: the model's first output, as PREDICTION() would, and its \
first number. Give the numbers as the argument or in the pipeline, as a list (or as a record with the \
model's input field)."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .description(self.description())
            .required("name", SyntaxShape::String, "The registered model to run")
            .optional(
                "input",
                SyntaxShape::Any,
                "The list of numbers (or the pipeline)",
            )
            .input_output_types(vec![
                (Type::Nothing, Type::record()),
                (Type::List(Box::new(Type::Number)), Type::record()),
                (Type::record(), Type::record()),
            ])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                description: "Score a ticket: days open, replies, VIP",
                example: "cbl prediction run triage [5 6 1]",
                result: None,
            },
            Example {
                description: "The same, from the pipeline",
                example: "[5 6 1] | cbl prediction run triage",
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

        #[cfg(feature = "enterprise")]
        {
            let name: String = call.req(0)?;
            let model = lock_registry().get(&name).cloned().ok_or_else(|| {
                LabeledError::new(format!("No predictive model named '{name}'"))
                    .with_label("register one with `cbl prediction register`", span)
            })?;
            let value = match call.opt::<Value>(1)? {
                Some(value) => value,
                None => input.into_value(span)?,
            };
            // a record holds the numbers under the input field
            let value = match value {
                Value::Record { val, .. } => {
                    val.get(&model.input_name).cloned().ok_or_else(|| {
                        LabeledError::new(format!("The record has no '{}' field", model.input_name))
                            .with_label(
                                "give a list of numbers, or a record with the input field",
                                span,
                            )
                    })?
                }
                other => other,
            };
            let numbers = match value {
                Value::List { vals, .. } => vals
                    .iter()
                    .map(|v| match v {
                        Value::Int { val, .. } => Ok(*val as f32),
                        Value::Float { val, .. } => Ok(*val as f32),
                        other => Err(LabeledError::new("Expected a list of numbers")
                            .with_label(format!("found {}", other.get_type()), other.span())),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                other => {
                    return Err(LabeledError::new("Expected a list of numbers")
                        .with_label(format!("found {}", other.get_type()), span));
                }
            };
            let output = model
                .run(&numbers)
                .map_err(|e| LabeledError::new("The model failed").with_label(e, span))?;
            return Ok(PipelineData::Value(
                Value::record(
                    record! {
                        "output" => Value::list(output.iter().map(|x| Value::float(*x, span)).collect(), span),
                        "score" => output.first().map(|x| Value::float(*x, span)).unwrap_or_else(|| Value::nothing(span)),
                        "runtime" => Value::string(model.model.runtime(), span),
                    },
                    span,
                ),
                None,
            ));
        }

        #[cfg(not(feature = "enterprise"))]
        {
            let _ = input;
            Err(not_enterprise(span))
        }
    }
}
