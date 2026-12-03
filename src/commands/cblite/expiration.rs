use crate::CouchbaseLitePlugin;
use crate::ops::expiration_ops;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape};

pub struct CblDocSetExpiration;

impl PluginCommand for CblDocSetExpiration {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc set-expiration"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
            .required(
                "expiration",
                SyntaxShape::String,
                "Expiration time (e.g., '30d', '24h', '3600s' or datetime)",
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
        "Set expiration time for a document"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl doc set-expiration doc123 30d",
                description: "Set document to expire in 30 days",
                result: None,
            },
            Example {
                example: "cbl doc set-expiration doc123 24h",
                description: "Set document to expire in 24 hours",
                result: None,
            },
            Example {
                example: "cbl doc set-expiration doc123 '2024-12-31 23:59:59'",
                description: "Set document to expire at specific datetime",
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
        let doc_id = call.req::<String>(0)?;
        let expiration = call.req::<String>(1)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();

        // Try to parse as duration first, then as datetime
        if let Ok(seconds) =
            expiration_ops::ExpirationOperations::parse_duration(&expiration, call.head)
        {
            expiration_ops::ExpirationOperations::set_expiration_with_params(
                &context,
                doc_id,
                seconds,
                db_name,
                db_path,
                encryption_key,
                scope,
                collection,
                call.head,
            )
        } else {
            // Try parsing as datetime
            expiration_ops::ExpirationOperations::set_expiration_datetime(
                &context,
                doc_id,
                db_name,
                db_path,
                encryption_key,
                scope,
                collection,
                expiration,
                call.head,
            )
        }
    }
}

pub struct CblDocGetExpiration;

impl PluginCommand for CblDocGetExpiration {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc get-expiration"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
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
        "Get expiration time for a document"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl doc get-expiration doc123",
            description: "Get expiration time for document 'doc123'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        expiration_ops::ExpirationOperations::get_expiration_with_params(
            &context,
            doc_id,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblDocRemoveExpiration;

impl PluginCommand for CblDocRemoveExpiration {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc remove-expiration"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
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
        "Remove expiration from a document (make it never expire)"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl doc remove-expiration doc123",
            description: "Remove expiration from document 'doc123'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        expiration_ops::ExpirationOperations::remove_expiration_with_params(
            &context,
            doc_id,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}
