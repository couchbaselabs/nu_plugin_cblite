use crate::CouchbaseLitePlugin;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, IntoPipelineData, LabeledError, PipelineData, Signature, Value};

pub struct CBMStatus;

impl PluginCommand for CBMStatus {
    type Plugin = CouchbaseLitePlugin;
    fn name(&self) -> &'static str {
        "cbm status"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbm status").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Couchbase Mobile plugin initialization status"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let init = plugin.get_plugin_status();
        Ok(Value::bool(init, call.head).into_pipeline_data())
    }
}
