//! Scopes command for CouchbaseLite plugin
//!
//! This module provides commands for managing scopes within databases.

use crate::CouchbaseLitePlugin;
use crate::ops::collection_ops;
use crate::sync_ext::LockExt;
use collection_ops::CollectionOperations;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value};

/// Command to list all scopes in the database
pub struct CBLScope;

impl PluginCommand for CBLScope {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl scope"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl scope").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "List all scopes in the current database"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.context.lock_or_recover();
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl cbm use <name>' to select a database", call.head)
        })?;

        let scope_names = database.scope_names().map_err(|e| {
            LabeledError::new("Failed to get scopes")
                .with_label(format!("Scope listing error: {}", e), call.head)
        })?;

        if scope_names.is_empty() {
            return Ok(nu_protocol::PipelineData::Value(
                Value::string("No scopes found", call.head),
                None,
            ));
        }

        let mut records = Vec::new();
        for name_value in scope_names {
            let name = name_value.as_str();
            let record: Vec<(String, nu_protocol::Value)> = vec![
                (
                    "name".to_string(),
                    nu_protocol::Value::string(name, call.head),
                ),
                (
                    "type".to_string(),
                    nu_protocol::Value::string("scope", call.head),
                ),
            ];
            records.push(nu_protocol::Value::record(
                nu_protocol::Record::from_iter(record),
                call.head,
            ));
        }

        Ok(nu_protocol::PipelineData::Value(
            nu_protocol::Value::list(records, call.head),
            None,
        ))
    }
}
pub struct CBLCollection;

impl PluginCommand for CBLCollection {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl collection"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl collection").category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "List all collections in the current scope"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.context.lock_or_recover();
        CollectionOperations::list_collections(&context, call.head)
    }
}

pub struct CblEnvCollectionCreate;

impl PluginCommand for CblEnvCollectionCreate {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl collection create"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("scope", SyntaxShape::String, "Scope name")
            .required("collection", SyntaxShape::String, "Collection name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Create a new collection in the specified scope"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl collection create _default mycollection",
            description: "Create collection 'mycollection' in scope '_default'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let scope = call.req::<String>(0)?;
        let collection = call.req::<String>(1)?;
        let context = plugin.get_context();
        let r = CollectionOperations::create_collection(&context, scope, collection, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CblEnvCollectionDelete;

impl PluginCommand for CblEnvCollectionDelete {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl collection delete"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("scope", SyntaxShape::String, "Scope name")
            .required("collection", SyntaxShape::String, "Collection name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Delete a collection from the specified scope"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl collection delete _default mycollection",
            description: "Delete collection 'mycollection' from scope '_default'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let scope = call.req::<String>(0)?;
        let collection = call.req::<String>(1)?;
        let context = plugin.get_context();
        let r = CollectionOperations::delete_collection(&context, scope, collection, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CblEnvCollectionExist;

impl PluginCommand for CblEnvCollectionExist {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl collection exist"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("scope", SyntaxShape::String, "Scope name")
            .required("collection", SyntaxShape::String, "Collection name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Verify if a collection from the specified scope exists"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl collection exist _default mycollection",
            description: "Verify if collection 'mycollection' from scope '_default' exists",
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
        let scope = call.req::<String>(0)?;
        let collection = call.req::<String>(1)?;
        let context = plugin.get_context();
        CollectionOperations::validate_collection_exists(
            &context,
            scope.as_str(),
            collection.as_str(),
            call.head,
        )
    }
}
