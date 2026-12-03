use crate::CouchbaseLitePlugin;
use crate::ops::query_ops;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape};

pub struct CblQuery;

impl PluginCommand for CblQuery {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl query"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("query", SyntaxShape::String, "N1QL query to execute")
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
            .named(
                "limit",
                SyntaxShape::Int,
                "Limit number of results",
                Some('l'),
            )
            .switch("explain", "Show query execution plan", Some('e'))
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Execute a N1QL query against the current database"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl query 'SELECT * FROM _default WHERE type = \"user\"'",
                description: "Query documents with type 'user'",
                result: None,
            },
            Example {
                example: "cbl query 'SELECT COUNT(*) as total FROM _default'",
                description: "Count total documents",
                result: None,
            },
            Example {
                example: "cbl query 'SELECT * FROM _default' --limit 10",
                description: "Limit query results",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let query_str = call.req::<String>(0)?;
        let limit = call.get_flag::<i64>("limit")?;
        let explain = call.has_flag("explain")?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        query_ops::QueryOperations::execute_query_with_params(
            &context,
            query_str,
            limit,
            explain,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}
