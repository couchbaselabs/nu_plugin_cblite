use crate::CouchbaseLitePlugin;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, LabeledError, PipelineData, Signature, Value};

#[derive(Clone)]
pub struct CBMClose;

impl PluginCommand for CBMClose {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbm close"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbm close").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Close the cbm plugin"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        // Disable GC during cleanup operations
        if let Err(e) = engine.set_gc_disabled(true) {
            eprintln!("Warning: Failed to disable GC: {}", e);
        }

        let mut context = plugin.get_context_mut();
        context.set_initialized(false);
        // Let go of the active database, so it isn't kept open (and undeletable) after closing
        context.release_active_database();
        context.recover_prompt(engine, call.head);

        // Return success confirmation
        Ok(PipelineData::Value(
            Value::string("Couchbase Mobile plugin closed successfully", call.head),
            None,
        ))
    }
}
