use crate::CouchbaseLitePlugin;
use crate::sync_ext::LockExt;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{
    Category, LabeledError, PipelineData, Signature, Spanned, SyntaxShape, Type, Value,
};
use std::fs::File;
use std::io::{BufReader, Read};

use std::thread;
use std::time::Duration;

pub struct StreamChars;

impl PluginCommand for StreamChars {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "stream-chars"
    }

    fn description(&self) -> &str {
        "stream-chars"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("path", SyntaxShape::Filepath, "Path to the file to stream")
            .named(
                "delay",
                SyntaxShape::Int,
                "Delay between characters in milliseconds (default: 50)",
                Some('d'),
            )
            .input_output_type(Type::Any, Type::String)
            .category(Category::Experimental)
    }

    fn run(
        &self,
        _plugin: &CouchbaseLitePlugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let path: Spanned<String> = call.req(0)?;
        let delay_ms: i64 = call.get_flag("delay")?.unwrap_or(50);
        let span = call.head;

        // Open and read the file
        let file = File::open(&path.item).map_err(|e| {
            LabeledError::new("Failed to open file".to_string())
                .with_label(format!("{}", e), path.span)
        })?;

        let mut reader = BufReader::new(file);
        let mut buffer = Vec::new();
        reader
            .read_to_end(&mut buffer)
            .map_err(|e| LabeledError::new(format!("Failed to read file: {}", e)))?;

        // Convert to string
        let content = String::from_utf8(buffer)
            .map_err(|e| LabeledError::new(format!("File contains invalid UTF-8: {}", e)))?;

        eprintln!("╭─ Streaming: {}", path.item);
        eprintln!("│ Press Ctrl+C to cancel");
        eprintln!("╰────────────────────────");

        // Create vector to hold all character values
        let mut char_values = Vec::new();

        // Stream characters with delay and interruption checking
        for (i, ch) in content.chars().enumerate() {
            // Check for cancellation
            if engine.signals().interrupted() {
                eprintln!(
                    "\n[Interrupted at character {}/{}]",
                    i + 1,
                    content.chars().count()
                );
                break;
            }

            // Print to stderr so it doesn't interfere with pipeline
            eprint!("{}", ch);

            // Add delay
            thread::sleep(Duration::from_millis(delay_ms as u64));

            // Store the character as a Value
            char_values.push(Value::string(ch.to_string(), span));
        }

        eprintln!("\n[Stream complete]");

        // Return as a list
        Ok(PipelineData::Value(Value::list(char_values, span), None))
    }
}

pub struct PauseStream;

impl PluginCommand for PauseStream {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "pause-stream"
    }

    fn signature(&self) -> Signature {
        Signature::build("pause-stream").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &str {
        "pause-stream"
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let ctx = plugin.get_context();
        let mut paused = ctx.paused.lock_or_recover();
        *paused = true;
        eprintln!("⏸ Stream paused");

        Ok(PipelineData::Value(
            Value::string("Stream paused", call.head),
            None,
        ))
    }
}

pub struct ResumeStream;

impl PluginCommand for ResumeStream {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "resume-stream"
    }

    fn signature(&self) -> Signature {
        Signature::build("resume-stream").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &str {
        "resume-stream"
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let ctx = plugin.get_context();
        let mut paused = ctx.paused.lock_or_recover();
        *paused = false;
        eprintln!("▶ Stream resumed");

        Ok(PipelineData::Value(
            Value::string("Stream resumed", call.head),
            None,
        ))
    }
}
