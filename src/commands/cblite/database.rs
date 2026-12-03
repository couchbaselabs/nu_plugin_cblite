//! Database file operations command for CouchbaseLite plugin
//!
//! This module provides commands for database file operations like checking existence,
//! copying, and deleting databases.

use crate::CouchbaseLitePlugin;
use crate::commands::utils;
use crate::ops::database_ops::DatabaseOperations;
use crate::ops::maintenance_ops;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape};
use std::path::Path;

/// Command to check if a database exists
pub struct CBLDatabaseExists;

impl PluginCommand for CBLDatabaseExists {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl db exists"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl db exists")
            .required("name", SyntaxShape::String, "Database name")
            .optional("directory", SyntaxShape::String, "Directory path")
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Check if a database exists"
    }

    fn run(
        &self,
        _plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let _name: String = call.req(0)?;
        let directory: Option<String> = call.opt(1)?;

        // Resolve the database path for consistent behavior
        let current_dir = engine.get_current_dir()?;
        let dir = directory.as_deref().unwrap_or(".");
        let db_path = Path::new(&current_dir).join(dir);

        // Use the resolved path for existence check
        let exists = db_path.exists();

        Ok(PipelineData::Value(
            nu_protocol::Value::bool(exists, call.head),
            None,
        ))
    }
}

/// Command to copy a database
pub struct CBLDatabaseCopy;

impl PluginCommand for CBLDatabaseCopy {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl db copy"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl db copy")
            .required("from_path", SyntaxShape::String, "Source database path")
            .required("to_name", SyntaxShape::String, "Target database name")
            .optional("directory", SyntaxShape::String, "Target directory")
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Copy a database to a new location"
    }

    fn run(
        &self,
        _plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let from_path: String = call.req(0)?;
        let to_name: String = call.req(1)?;
        let directory: Option<String> = call.opt(2)?;
        let current_dir = engine.get_current_dir()?;
        let db_path = utils::rename_file_path(directory.as_deref(), &current_dir)?;
        let parent_db_path = db_path.parent();
        match parent_db_path {
            Some(path) => {
                if !path.exists() {
                    return Ok(PipelineData::Value(
                        nu_protocol::Value::string(
                            format!("Database parent folder '{}' not found", path.display()),
                            call.head,
                        ),
                        None,
                    ));
                }
            }
            None => {
                return Ok(PipelineData::Value(
                    nu_protocol::Value::string("Database parent folder not found", call.head),
                    None,
                ));
            }
        }

        let path_str = db_path.to_string_lossy().to_string();
        DatabaseOperations::copy_database(from_path, to_name, Some(path_str), call.head)
    }
}

/// Command to delete a database
pub struct CBLDatabaseDelete;

impl PluginCommand for CBLDatabaseDelete {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl db delete"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl db delete")
            .required("name", SyntaxShape::String, "Database name")
            .optional("directory", SyntaxShape::String, "Directory path")
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Delete a database file"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name: String = call.req(0)?;
        let directory: Option<String> = call.opt(1)?;

        let current_dir = engine.get_current_dir()?;
        let db_path = utils::rename_file_path(directory.as_deref(), &current_dir)?;

        if !db_path.exists() {
            return Ok(PipelineData::Value(
                nu_protocol::Value::string(format!("Database '{}' not found", name), call.head),
                None,
            ));
        }

        // If the plugin has this database open as its active one, let go of it first: an open
        // database can't be deleted.
        plugin.get_context_mut().release_database(&name, &db_path);

        let path_str = db_path.to_string_lossy().to_string();
        DatabaseOperations::delete_database(name, Some(path_str), call.head)
    }
}

pub struct CblEnvMaintenance;

impl PluginCommand for CblEnvMaintenance {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl db maintenance"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "type",
                SyntaxShape::String,
                "Maintenance type (compact, reindex, integrity-check, optimize, full-optimize)",
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Perform database maintenance operations"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl db maintenance compact",
                description: "Compact the database file and delete unused attachments",
                result: None,
            },
            Example {
                example: "cbl db maintenance reindex",
                description: "Rebuild the entire database's indexes",
                result: None,
            },
            Example {
                example: "cbl db maintenance integrity-check",
                description: "Check for the database's corruption",
                result: None,
            },
            Example {
                example: "cbl db maintenance optimize",
                description: "Partially scan indexes to gather database statistics",
                result: None,
            },
            Example {
                example: "cbl db maintenance full-optimize",
                description: "Fully scan all indexes to gather database statistics",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let maintenance_type = call.req::<String>(0)?;
        let context = plugin.get_context();
        let r = maintenance_ops::MaintenanceOperations::perform_maintenance(
            &context,
            maintenance_type,
            call.head,
        );

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}
