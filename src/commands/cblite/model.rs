//! `cbl model info`: what a model file (ONNX or LiteRT) takes and gives.

use crate::CouchbaseLitePlugin;
use crate::model_io::{self, SignatureInfo, TensorInfo};
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{
    Category, Example, LabeledError, PipelineData, Signature, Span, SyntaxShape, Type, Value,
    record,
};

/// A dimension: a number when it is one, a name (`batch`, `sequence`) otherwise.
fn dimension(dim: &str, span: Span) -> Value {
    match dim.parse::<i64>() {
        Ok(n) => Value::int(n, span),
        Err(_) => Value::string(dim, span),
    }
}

fn tensors(list: &[TensorInfo], span: Span) -> Value {
    Value::list(
        list.iter()
            .map(|t| {
                Value::record(
                    record! {
                        "name" => Value::string(&t.name, span),
                        "dtype" => Value::string(&t.dtype, span),
                        "shape" => Value::list(t.shape.iter().map(|d| dimension(d, span)).collect(), span),
                    },
                    span,
                )
            })
            .collect(),
        span,
    )
}

fn signature_value(signature: &SignatureInfo, span: Span) -> Value {
    Value::record(
        record! {
            "name" => Value::string(&signature.name, span),
            "inputs" => tensors(&signature.inputs, span),
            "outputs" => tensors(&signature.outputs, span),
        },
        span,
    )
}

pub struct CblModelInfo;

impl PluginCommand for CblModelInfo {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl model info"
    }

    fn description(&self) -> &str {
        "Show what an ONNX or LiteRT (.tflite) model takes and gives"
    }

    fn extra_description(&self) -> &str {
        "Gives the model's format, what runs it in the plugin, and its signatures: for each, the name, \
type and shape of every input and output (-1, or a name, for a dimension that varies). A .tflite model \
can have several signatures (a text embedder: embed_64, embed_512...); an ONNX model has one. Reading a \
.tflite model needs a plugin built with `--features litert`. Useful before `cbl prediction register` or \
`cbl embedder register`."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "path",
                SyntaxShape::Filepath,
                "The .onnx or .tflite model file",
            )
            .input_output_types(vec![(Type::Nothing, Type::record())])
            .category(Category::Database)
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl model info ./model.onnx",
                description: "Inputs and outputs of an ONNX model",
                result: None,
            },
            Example {
                example: "cbl model info ./granite.tflite | get signatures.0.inputs",
                description: "The inputs of the first signature of a LiteRT model",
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
        let path: std::path::PathBuf = call.req(0)?;
        let info = model_io::inspect(&path)
            .map_err(|e| LabeledError::new("Can't read the model").with_label(e, span))?;
        Ok(PipelineData::Value(
            Value::record(
                record! {
                    "path" => Value::string(path.display().to_string(), span),
                    "format" => Value::string(info.format, span),
                    "runtime" => Value::string(info.runtime, span),
                    "signatures" => Value::list(
                        info.signatures.iter().map(|s| signature_value(s, span)).collect(),
                        span,
                    ),
                },
                span,
            ),
            None,
        ))
    }
}
