use crate::CouchbaseLitePlugin;
use crate::ops::watch_ops::WatchOperations;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value};
use std::time::Duration;

pub struct CblWatch;

impl PluginCommand for CblWatch {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl watch"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .named(
                "query",
                SyntaxShape::String,
                "Watch the results of this N1QL query (a live query) instead of the collection's documents",
                Some('q'),
            )
            .named(
                "max-events",
                SyntaxShape::Int,
                "Stop after this many events",
                Some('n'),
            )
            .named(
                "timeout",
                SyntaxShape::Duration,
                "Stop after this long",
                Some('t'),
            )
            .named(
                "heartbeat",
                SyntaxShape::Duration,
                "Emit a {type: heartbeat} event this often while idle, so the watch ends soon after its reader goes away (e.g. a killed job) instead of at the next change",
                None,
            )
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "path",
                SyntaxShape::String,
                "Database path (uses context if not provided)",
                Some('p'),
            )
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key (uses context if not provided)",
                Some('k'),
            )
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
            )
            .named(
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Stream change events: documents changed in a collection, or new results of a live query"
    }

    fn extra_description(&self) -> &str {
        "Without --query, emits {type: change, collection, doc_ids, timestamp} after each batch of \
         document changes. With --query, emits {type: results, rows, timestamp}: first the current \
         results, then again whenever they change. Runs until interrupted (Ctrl+C), --max-events or \
         --timeout. If the reader falls behind, an {type: overflow} event replaces dropped events. \
         Nushell only tells the plugin that the reader is gone (a killed job, a closed pipe) when the \
         plugin writes: on a quiet collection use --heartbeat so the watch, and the database \
         connection it holds, end soon after."
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl watch --timeout 1min",
                description: "Print which documents change in the current collection for a minute",
                result: None,
            },
            Example {
                example: "cbl watch --query 'SELECT count(*) AS n FROM _' --max-events 3",
                description: "Follow a live query for three result sets",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let query = call.get_flag::<String>("query")?;
        let max_events = call
            .get_flag::<i64>("max-events")?
            .map(|n| n.max(0) as usize);
        let timeout = match call.get_flag::<Value>("timeout")? {
            Some(value) => {
                let nanos = value.as_duration()?;
                Some(Duration::from_nanos(nanos.max(0) as u64))
            }
            None => None,
        };
        let heartbeat = match call.get_flag::<Value>("heartbeat")? {
            Some(value) => Some(Duration::from_nanos(value.as_duration()?.max(1) as u64)),
            None => None,
        };
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        WatchOperations::watch(
            engine,
            &context,
            query,
            max_events,
            timeout,
            heartbeat,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}
