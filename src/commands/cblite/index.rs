use crate::CouchbaseLitePlugin;
use crate::ops::index_ops;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape};

pub struct CblIndexCreate;

impl PluginCommand for CblIndexCreate {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl index create"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Index name")
            .required("expression", SyntaxShape::String, "Index expression (e.g., '[\".field\"]' or '{\"WHAT\": [[\".field\"]], \"WHERE\": [\"condition\"]}')")
            .optional("condition", SyntaxShape::String, "Optional WHERE condition for partial indexes")
            .named("database", SyntaxShape::String, "Database name (uses context if not provided)", Some('d'))
            .named("db-path", SyntaxShape::String, "Database path (uses context if not provided)", Some('p'))
            .named("encryption-key", SyntaxShape::String, "Database encryption key (uses context if not provided)", Some('k'))
            .named("scope", SyntaxShape::String, "Scope name (uses context if not provided)", Some('s'))
            .named("collection", SyntaxShape::String, "Collection name (uses context if not provided)", Some('c'))
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Create a value index on a collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl index create myindex '[\".name\"]'",
                description: "Create a simple index on the 'name' field",
                result: None,
            },
            Example {
                example: "cbl index create myindex '{\"WHAT\": [[\".name\", \".age\"]], \"WHERE\": [\"=\", [\".status\"], \"active\"]}'",
                description: "Create a partial index on name and age fields where status is active",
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
        let index_name = call.req::<String>(0)?;
        let expression = call.req::<String>(1)?;
        let condition = call.opt::<String>(2)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        index_ops::IndexOperations::create_index(
            &context,
            index_name,
            expression,
            condition,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblIndexCreateArray;

impl PluginCommand for CblIndexCreateArray {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl index create-array"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Index name")
            .required(
                "path",
                SyntaxShape::String,
                "Array path expression (e.g., 'likes' or 'contacts[].phones')",
            )
            .optional(
                "condition",
                SyntaxShape::String,
                "Optional condition field for nested arrays",
            )
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "db-path",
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
        "Create an array index for querying array fields"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl index create-array likes_index 'likes'",
                description: "Create an array index on the 'likes' field",
                result: None,
            },
            Example {
                example: "cbl index create-array phones_index 'contacts[].phones' 'type'",
                description: "Create an array index on nested phones with condition on type",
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
        let index_name = call.req::<String>(0)?;
        let path = call.req::<String>(1)?;
        let condition = call.opt::<String>(2)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        index_ops::IndexOperations::create_array_index(
            &context,
            index_name,
            path,
            condition,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblIndexList;

impl PluginCommand for CblIndexList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl index list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "db-path",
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
        "List all indexes in the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl index list",
            description: "List all indexes in the current collection",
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
        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        index_ops::IndexOperations::list_indexes(
            &context,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblIndexGet;

impl PluginCommand for CblIndexGet {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl index get"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Index name")
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "db-path",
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
        "Get information about a specific index"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl index get myindex",
            description: "Get information about index 'myindex'",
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
        let index_name = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        index_ops::IndexOperations::get_index(
            &context,
            index_name,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblIndexDelete;

impl PluginCommand for CblIndexDelete {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl index delete"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Index name")
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "db-path",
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
        "Delete an index from the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl index delete myindex",
            description: "Delete index 'myindex'",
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
        let index_name = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        index_ops::IndexOperations::delete_index(
            &context,
            index_name,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}
