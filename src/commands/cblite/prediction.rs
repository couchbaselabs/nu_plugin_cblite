use crate::CouchbaseLitePlugin;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{
    Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value,
};

#[cfg(feature = "enterprise")]
use couchbase_lite::{
    register_predictive_model, unregister_predictive_model, PredictiveModel,
    Dict, MutableDict,
};

// ── Fixed-score stub ──────────────────────────────────────────────────────────

/// Returns `{score: 1.0}` for every input. Used when no model path is provided.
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

// ── ONNX model via tract ──────────────────────────────────────────────────────

/// Runs an ONNX model for each prediction.
///
/// Input convention: the input dict must contain a key matching `input_name`
/// (default: `"input"`) whose value is a JSON array of floats — this becomes
/// the model's first input tensor (shape [1, N]).
///
/// Output convention: the model's first output tensor is flattened and
/// returned as `output_name` (default: `"output"`). The first element is also
/// exposed as `"score"` for `PREDICTION().score` compatibility.
///
/// `TypedRunnableModel` is `Send + Sync` so this satisfies `PredictiveModel`'s bound.
#[cfg(feature = "enterprise")]
struct OnnxModel {
    plan: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel<tract_onnx::prelude::TypedModel>>,
    input_name: String,
    output_name: String,
}

#[cfg(feature = "enterprise")]
impl PredictiveModel for OnnxModel {
    fn predict(&self, input: Dict) -> Option<MutableDict> {
        use tract_onnx::prelude::*;

        // Extract the input vector straight from the Fleece dict.
        // Lists are native arrays; documents written by older versions of the plugin stored them
        // as JSON text, so fall back to parsing a string value.
        let field = input.get(&self.input_name);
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

        // Build input tensor: shape [1, N]
        let len = floats.len();
        let tensor = tract_ndarray::Array2::from_shape_vec((1, len), floats)
            .ok()?
            .into_tensor()
            .into_tvalue();

        // Run inference
        let outputs = self.plan.run(tvec![tensor]).ok()?;
        let output_tensor = outputs.into_iter().next()?.into_tensor();

        // Flatten output to f64 vec — use to_array_view for layout-safe access
        let output_floats: Vec<f64> = output_tensor
            .to_array_view::<f32>()
            .ok()?
            .iter()
            .map(|&f| f as f64)
            .collect();

        // Build result dict
        let mut out = MutableDict::new();

        // Always expose the raw output array
        // (Fleece MutableDict doesn't support arrays directly, so encode as JSON string)
        let output_json = serde_json::to_string(&output_floats).unwrap_or_default();
        out.at(&self.output_name).put_string(&output_json);

        // Expose first element as "score" for PREDICTION().score compatibility
        if let Some(&first) = output_floats.first() {
            out.at("score").put_f64(first);
        }

        Some(out)
    }
}

/// Load and compile an ONNX model from disk.
#[cfg(feature = "enterprise")]
fn load_onnx(
    path: &str,
    input_name: &str,
    output_name: &str,
    span: nu_protocol::Span,
) -> Result<OnnxModel, LabeledError> {
    use tract_onnx::prelude::*;

    let plan = tract_onnx::onnx()
        .model_for_path(path)
        .map_err(|e| LabeledError::new(format!("Failed to load ONNX model: {e}"))
            .with_label("check the file path and format", span))?
        .into_optimized()
        .map_err(|e| LabeledError::new(format!("Failed to optimise ONNX model: {e}"))
            .with_label("model optimisation failed", span))?
        .into_runnable()
        .map_err(|e| LabeledError::new(format!("Failed to compile ONNX model: {e}"))
            .with_label("model compilation failed", span))?;

    Ok(OnnxModel {
        plan: std::sync::Arc::new(plan),
        input_name: input_name.to_string(),
        output_name: output_name.to_string(),
    })
}

// ── cbl prediction register ───────────────────────────────────────────────────

pub struct CblPredictionRegister;

impl PluginCommand for CblPredictionRegister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str { "cbl prediction register" }

    fn description(&self) -> &str {
        "Register a predictive model for use in PREDICTION() queries"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .description(self.description())
            .required("name", SyntaxShape::String, "Model name used in PREDICTION() expressions")
            .named("onnx", SyntaxShape::String, "Path to an ONNX model file", None)
            .named("input-field",  SyntaxShape::String, "Input dict key containing the float array (default: input)",  None)
            .named("output-field", SyntaxShape::String, "Output dict key for the result array (default: output)", None)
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
            let onnx_path: Option<String> = call.get_flag("onnx")?;
            let input_field  = call.get_flag::<String>("input-field")?.unwrap_or_else(|| "input".into());
            let output_field = call.get_flag::<String>("output-field")?.unwrap_or_else(|| "output".into());

            match onnx_path {
                Some(path) => {
                    let model = load_onnx(&path, &input_field, &output_field, span)?;
                    register_predictive_model(&name, model);
                }
                None => {
                    register_predictive_model(&name, FixedScoreModel);
                }
            }

            return Ok(PipelineData::Value(
                Value::string(format!("Registered predictive model '{name}'"), span),
                None,
            ));
        }

        #[cfg(not(feature = "enterprise"))]
        {
            let _name: String = call.req(0)?;
            Err(LabeledError::new("Predictive queries require the enterprise feature flag")
                .with_label("enterprise feature not enabled", span))
        }
    }
}

// ── cbl prediction unregister ─────────────────────────────────────────────────

pub struct CblPredictionUnregister;

impl PluginCommand for CblPredictionUnregister {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str { "cbl prediction unregister" }
    fn description(&self) -> &str { "Unregister a previously registered predictive model" }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .description(self.description())
            .required("name", SyntaxShape::String, "Model name to unregister")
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
            unregister_predictive_model(&name);
            return Ok(PipelineData::Value(
                Value::string(format!("Unregistered predictive model '{name}'"), span),
                None,
            ));
        }

        #[cfg(not(feature = "enterprise"))]
        {
            let _name: String = call.req(0)?;
            Err(LabeledError::new("Predictive queries require the enterprise feature flag")
                .with_label("enterprise feature not enabled", span))
        }
    }
}
