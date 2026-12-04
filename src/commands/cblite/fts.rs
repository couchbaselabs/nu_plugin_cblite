//! Full-Text Search (FTS) commands for Couchbase Lite plugin
//!
//! This module provides commands for creating, managing, and using
//! full-text search indexes in Couchbase Lite databases.

use crate::CouchbaseLitePlugin;
use crate::ops::fts_ops::{DbSelect, FtsIndexOperation, FtsSearchOperation};
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value};

/// The `--database`, `--path` and `--encryption-key` flags, shared by the fts commands.
fn with_db_flags(signature: Signature) -> Signature {
    signature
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
}

fn db_select(call: &EvaluatedCall) -> Result<DbSelect, LabeledError> {
    Ok(DbSelect {
        name: call.get_flag("database")?,
        path: call.get_flag("path")?,
        key: call.get_flag("encryption-key")?,
    })
}

/// Command to create a full-text search index
pub struct CblFtsIndexCreate;

impl PluginCommand for CblFtsIndexCreate {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl fts index create"
    }

    fn signature(&self) -> Signature {
        let signature = Signature::build(self.name())
            .description(self.description())
            .required("index_name", SyntaxShape::String, "Name of the FTS index")
            .required(
                "expressions",
                SyntaxShape::List(Box::new(SyntaxShape::String)),
                "List of expressions to index",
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
                "language",
                SyntaxShape::String,
                "Language for text analysis (default: en)",
                Some('l'),
            )
            .named(
                "ignore-accents",
                SyntaxShape::Boolean,
                "Ignore accents in search (default: false)",
                Some('i'),
            )
            .category(Category::Custom("cbl".into()));
        with_db_flags(signature)
    }

    fn description(&self) -> &str {
        "Create a full-text search index on specified collections"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                description: "Create a basic FTS index on a collection",
                example: "cbl fts index create my_index [\"title\", \"content\"]",
                result: None,
            },
            Example {
                description: "Create an FTS index with custom scope and collection",
                example: "cbl fts index create blog_index [\"title\", \"body\"] --scope blog --collection posts",
                result: None,
            },
            Example {
                description: "Create an FTS index with language configuration",
                example: "cbl fts index create docs_index [\"title\", \"description\"] --language fr --ignore-accents true",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;
        let index_name: String = call.req(0)?;
        let expressions: Vec<String> = call.req(1)?;

        let scope: Option<String> = call.get_flag("scope")?;
        let collection: Option<String> = call.get_flag("collection")?;
        let language: Option<String> = call.get_flag("language")?;
        let ignore_accents: Option<bool> = call.get_flag("ignore-accents")?;

        let db = db_select(call)?;
        let context = plugin.get_context();
        FtsIndexOperation::create_index(
            &context,
            &index_name,
            &expressions,
            &db,
            scope.as_deref(),
            collection.as_deref(),
            language.as_deref(),
            ignore_accents.unwrap_or(false),
            span,
        )
        .map(|result| PipelineData::Value(Value::string(result, span), None))
    }
}

/// Command to list all FTS indexes
pub struct CblFtsIndexList;

impl PluginCommand for CblFtsIndexList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl fts index list"
    }

    fn signature(&self) -> Signature {
        let signature = Signature::build(self.name())
            .description(self.description())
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
            .category(Category::Custom("cbl".into()));
        with_db_flags(signature)
    }

    fn description(&self) -> &str {
        "List all full-text search indexes"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                description: "List all FTS indexes",
                example: "cbl fts index list",
                result: None,
            },
            Example {
                description: "List FTS indexes for a specific scope",
                example: "cbl fts index list --scope blog",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;
        let scope: Option<String> = call.get_flag("scope")?;
        let collection: Option<String> = call.get_flag("collection")?;

        let db = db_select(call)?;
        let context = plugin.get_context();
        let operation = FtsIndexOperation::new();

        operation
            .list_indexes(&context, &db, scope.as_deref(), collection.as_deref(), span)
            .map(|result| PipelineData::Value(result, None))
    }
}

/// Command to delete an FTS index
pub struct CblFtsIndexDelete;

impl PluginCommand for CblFtsIndexDelete {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl fts index delete"
    }

    fn signature(&self) -> Signature {
        let signature = Signature::build(self.name())
            .description(self.description())
            .required(
                "index_name",
                SyntaxShape::String,
                "Name of the FTS index to delete",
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
            .category(Category::Custom("cbl".into()));
        with_db_flags(signature)
    }

    fn description(&self) -> &str {
        "Delete a full-text search index"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            description: "Delete an FTS index",
            example: "cbl fts index delete my_index",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;
        let index_name: String = call.req(0)?;
        let scope: Option<String> = call.get_flag("scope")?;
        let collection: Option<String> = call.get_flag("collection")?;

        let db = db_select(call)?;
        let context = plugin.get_context();
        let operation = FtsIndexOperation::new();

        operation
            .delete_index(
                &context,
                &index_name,
                &db,
                scope.as_deref(),
                collection.as_deref(),
                span,
            )
            .map(|result| PipelineData::Value(Value::string(result, span), None))
    }
}

/// Command to search using full-text search
pub struct CblFtsSearch;

impl PluginCommand for CblFtsSearch {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl fts search"
    }

    fn description(&self) -> &str {
        "Search documents using full-text search"
    }
    fn signature(&self) -> Signature {
        let signature = Signature::build(self.name())
            .description(self.description())
            .required(
                "index_name",
                SyntaxShape::String,
                "Name of the FTS index to search",
            )
            .required("query", SyntaxShape::String, "Search query string")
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
                "Maximum number of results (default: 100)",
                Some('l'),
            )
            .named(
                "offset",
                SyntaxShape::Int,
                "Number of results to skip (default: 0)",
                Some('o'),
            )
            .category(Category::Custom("cbl".into()));
        with_db_flags(signature)
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                description: "Basic full-text search",
                example: "cbl fts search my_index \"search terms\"",
                result: None,
            },
            Example {
                description: "Search with a limit",
                example: "cbl fts search docs_index \"rust programming\" --limit 50",
                result: None,
            },
            Example {
                description: "Search a collection of another scope",
                example: "cbl fts search blog_index \"machine learning\" --scope blog --collection posts",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &CouchbaseLitePlugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let span = call.head;
        let index_name: String = call.req(0)?;
        let query: String = call.req(1)?;

        let scope: Option<String> = call.get_flag("scope")?;
        let collection: Option<String> = call.get_flag("collection")?;
        let limit: Option<i64> = call.get_flag("limit")?;
        let offset: Option<i64> = call.get_flag("offset")?;

        let db = db_select(call)?;
        let context = plugin.get_context();
        let operation = FtsSearchOperation::new();

        operation.search(
            &context,
            &index_name,
            &query,
            &db,
            scope.as_deref(),
            collection.as_deref(),
            limit.unwrap_or(100) as usize,
            offset.unwrap_or(0) as usize,
            span,
        )
    }
}
