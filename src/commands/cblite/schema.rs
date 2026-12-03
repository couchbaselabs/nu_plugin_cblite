//! Schema command for CouchbaseLite plugin
//!
//! This module provides commands for exporting and importing database schemas.

use crate::CouchbaseLitePlugin;
use crate::sync_ext::LockExt;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value};

use crate::commands::utils::rename_file_path;
use serde::{Deserialize, Serialize};

/// Schema data structure for export/import
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaData {
    pub version: String,
    pub database: String,
    pub scopes: Vec<ScopeData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeData {
    pub name: String,
    pub collections: Vec<CollectionData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionData {
    pub name: String,
    /// Index definitions to create on import. Couchbase Lite does not expose the definition of an
    /// existing index, so an export leaves this empty; write entries by hand to have them created.
    pub indexes: Vec<IndexData>,
    /// Names of the indexes the collection had at export time (information only, ignored on import).
    #[serde(default)]
    pub index_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexData {
    pub name: String,
    pub expression: String,
    pub condition: Option<String>,
    pub index_type: String,
}

/// Command to export database schema
pub struct CblSchemaExport;

impl PluginCommand for CblSchemaExport {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl schema export"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl schema export")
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
                "output",
                SyntaxShape::String,
                "Output file path (defaults to stdout)",
                Some('o'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Export database schema including scopes, collections, and indexes"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl schema export",
                description: "Export schema of current database to stdout",
                result: None,
            },
            Example {
                example: "cbl schema export --output schema.json",
                description: "Export schema to a JSON file",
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
        let context = plugin.context.lock_or_recover();
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl cbm use <name>' to select a database", call.head)
        })?;

        let output_path = call.get_flag::<String>("output")?;

        let current_dir = engine.get_current_dir()?;
        let export_path = rename_file_path(output_path.as_deref(), &current_dir)?;

        if export_path.parent().is_some_and(|parent| !parent.exists()) {
            return Ok(PipelineData::Value(
                nu_protocol::Value::string(
                    format!("Export parent folder '{}' not found", export_path.display()),
                    call.head,
                ),
                None,
            ));
        }

        // Collect schema data
        let schema_data = collect_schema_data(&database, call.head)?;

        if output_path.is_some() {
            // Write to file
            let json_data = serde_json::to_string_pretty(&schema_data).map_err(|e| {
                LabeledError::new("Failed to serialize schema data")
                    .with_label(format!("Serialization error: {}", e), call.head)
            })?;

            std::fs::write(&export_path, json_data).map_err(|e| {
                LabeledError::new("Failed to write schema file")
                    .with_label(format!("File write error: {}", e), call.head)
            })?;

            Ok(PipelineData::Value(
                Value::string(
                    format!("Schema exported to: {}", export_path.display()),
                    call.head,
                ),
                None,
            ))
        } else {
            // Output to stdout as JSON
            let json_data = serde_json::to_string_pretty(&schema_data).map_err(|e| {
                LabeledError::new("Failed to serialize schema data")
                    .with_label(format!("Serialization error: {}", e), call.head)
            })?;

            Ok(PipelineData::Value(
                Value::string(json_data, call.head),
                None,
            ))
        }
    }
}

/// Command to import database schema
pub struct CblSchemaImport;

impl PluginCommand for CblSchemaImport {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl schema import"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl schema import")
            .required("file", SyntaxShape::String, "Schema file to import")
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
            .switch(
                "dry-run",
                "Show what would be imported without making changes",
                Some('n'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Import database schema from a file"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl schema import schema.json",
                description: "Import schema from JSON file to current database",
                result: None,
            },
            Example {
                example: "cbl schema import schema.json --dry-run",
                description: "Show what would be imported without making changes",
                result: None,
            },
            Example {
                example: "cbl schema import schema.json --database mydb",
                description: "Import schema to a specific registered database",
                result: None,
            },
            Example {
                example: "cbl schema import schema.json --db-path /path/to/db --database newdb",
                description: "Import schema to a new database at specified path",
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
        let file_path = call.req::<String>(0)?;
        let current_dir = engine.get_current_dir()?;
        let import_path = rename_file_path(Some(file_path.as_str()), &current_dir)?;

        if !import_path.exists() {
            return Ok(PipelineData::Value(
                nu_protocol::Value::string(
                    format!("Import file '{}' not found", import_path.display()),
                    call.head,
                ),
                None,
            ));
        }

        let dry_run = call.has_flag("dry-run")?;

        // Handle database selection parameters
        let database_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;

        // Read and parse schema file
        let file_content = std::fs::read_to_string(&import_path).map_err(|e| {
            LabeledError::new("Failed to read schema file")
                .with_label(format!("File read error: {}", e), call.head)
        })?;

        let schema_data: SchemaData = serde_json::from_str(&file_content).map_err(|e| {
            LabeledError::new("Failed to parse schema file")
                .with_label(format!("Parse error: {}", e), call.head)
        })?;

        if dry_run {
            // Show what would be imported
            show_import_preview(&schema_data, call.head)
        } else {
            // Get or create database for import
            let database =
                get_database_for_import(plugin, database_name, db_path, encryption_key, call.head)?;

            import_schema_data(&database, &schema_data, call.head)?;

            Ok(PipelineData::Value(
                Value::string("Schema imported successfully", call.head),
                None,
            ))
        }
    }
}

/// Collect schema data from database
fn collect_schema_data(
    database: &couchbase_lite::Database,
    span: nu_protocol::Span,
) -> Result<SchemaData, LabeledError> {
    let mut scopes_data = Vec::new();

    // Get all scopes
    let scope_names = database.scope_names().map_err(|e| {
        LabeledError::new("Failed to get scopes")
            .with_label(format!("Scope listing error: {}", e), span)
    })?;

    for scope_name in scope_names {
        // Get collections for this scope
        let collections = database.collection_names(scope_name.clone()).map_err(|e| {
            LabeledError::new("Failed to get collections")
                .with_label(format!("Collection listing error: {}", e), span)
        })?;

        let mut collections_data = Vec::new();

        for collection_name in collections {
            // Couchbase Lite only gives the names of the indexes, not their definitions.
            let index_names = database
                .scope(scope_name.clone())
                .ok()
                .flatten()
                .and_then(|scope| scope.collection(collection_name.clone()).ok().flatten())
                .and_then(|collection| collection.get_index_names().ok())
                .map(|names| {
                    (&names)
                        .into_iter()
                        .filter_map(|v| v.as_string().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            collections_data.push(CollectionData {
                name: collection_name,
                indexes: Vec::new(),
                index_names,
            });
        }

        scopes_data.push(ScopeData {
            name: scope_name,
            collections: collections_data,
        });
    }

    Ok(SchemaData {
        version: "1.0".to_string(),
        database: database.name().to_string(),
        scopes: scopes_data,
    })
}

/// Show preview of what would be imported
fn show_import_preview(
    schema_data: &SchemaData,
    span: nu_protocol::Span,
) -> Result<PipelineData, LabeledError> {
    let mut records = Vec::new();

    for scope in &schema_data.scopes {
        for collection in &scope.collections {
            for index in &collection.indexes {
                let record: Vec<(String, nu_protocol::Value)> = vec![
                    ("scope".to_string(), Value::string(&scope.name, span)),
                    (
                        "collection".to_string(),
                        Value::string(&collection.name, span),
                    ),
                    ("index".to_string(), Value::string(&index.name, span)),
                    ("type".to_string(), Value::string(&index.index_type, span)),
                    (
                        "expression".to_string(),
                        Value::string(&index.expression, span),
                    ),
                ];
                records.push(Value::record(nu_protocol::Record::from_iter(record), span));
            }

            // Also show collections without indexes
            if collection.indexes.is_empty() {
                let record: Vec<(String, nu_protocol::Value)> = vec![
                    ("scope".to_string(), Value::string(&scope.name, span)),
                    (
                        "collection".to_string(),
                        Value::string(&collection.name, span),
                    ),
                    ("index".to_string(), Value::string("", span)),
                    ("type".to_string(), Value::string("collection", span)),
                    ("expression".to_string(), Value::string("", span)),
                ];
                records.push(Value::record(nu_protocol::Record::from_iter(record), span));
            }
        }

        // Also show scopes without collections
        if scope.collections.is_empty() {
            let record: Vec<(String, nu_protocol::Value)> = vec![
                ("scope".to_string(), Value::string(&scope.name, span)),
                ("collection".to_string(), Value::string("", span)),
                ("index".to_string(), Value::string("", span)),
                ("type".to_string(), Value::string("scope", span)),
                ("expression".to_string(), Value::string("", span)),
            ];
            records.push(Value::record(nu_protocol::Record::from_iter(record), span));
        }
    }

    Ok(PipelineData::Value(Value::list(records, span), None))
}

/// Get database for import operation, handling database selection parameters
fn get_database_for_import(
    plugin: &CouchbaseLitePlugin,
    database_name: Option<String>,
    db_path: Option<String>,
    encryption_key: Option<String>,
    span: nu_protocol::Span,
) -> Result<couchbase_lite::Database, LabeledError> {
    // If database name is provided, try to use it
    if let Some(db_name) = database_name {
        // Check if database is registered
        let context = plugin.context.lock_or_recover();
        if let Some(_db_info) = context.get_registered_databases().get(&db_name) {
            // Database is registered, use it
            drop(context);
            let mut plugin_context = plugin.context.lock_or_recover();
            plugin_context.use_database(&db_name).map_err(|e| {
                LabeledError::new("Failed to use specified database")
                    .with_label(format!("Database error: {}", e), span)
            })?;

            plugin_context.get_active_database().ok_or_else(|| {
                LabeledError::new("Failed to get database after selection")
                    .with_label("Database selection failed", span)
            })
        } else {
            // Database is not registered, but we have a path
            if let Some(path) = db_path {
                drop(context);
                let mut _plugin_context = plugin.context.lock_or_recover();

                // Create database configuration
                let config = couchbase_lite::DatabaseConfiguration {
                    directory: std::path::Path::new(&path),
                    encryption_key: encryption_key.and_then(|_k| {
                        #[cfg(feature = "enterprise")]
                        {
                            couchbase_lite::EncryptionKey::new_from_password(
                                couchbase_lite::EncryptionAlgorithm::AES256,
                                _k.as_str(),
                            )
                        }
                        #[cfg(not(feature = "enterprise"))]
                        {
                            None
                        }
                    }),
                };

                // Open database with the provided configuration
                let database =
                    couchbase_lite::Database::open(&db_name, Some(config)).map_err(|e| {
                        LabeledError::new("Failed to open specified database")
                            .with_label(format!("Database open error: {}", e), span)
                    })?;

                Ok(database)
            } else {
                Err(
                    LabeledError::new("Database not registered and no path provided").with_label(
                        "Use 'cbl cbm register <name> <path>' first or provide --db-path",
                        span,
                    ),
                )
            }
        }
    } else {
        // No database name provided, use active database
        let context = plugin.context.lock_or_recover();
        context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl cbm use <name>' to select a database", span)
        })
    }
}

/// Import schema data into database
fn import_schema_data(
    database: &couchbase_lite::Database,
    schema_data: &SchemaData,
    span: nu_protocol::Span,
) -> Result<(), LabeledError> {
    // Import each scope in the schema
    for scope_data in &schema_data.scopes {
        // Scopes are created automatically when creating collections, so we don't need explicit scope creation

        // Import each collection in the scope
        for collection_data in &scope_data.collections {
            // Create the collection (this will also create the scope if it doesn't exist)
            database
                .create_collection(collection_data.name.clone(), scope_data.name.clone())
                .map_err(|e| {
                    LabeledError::new("Failed to create collection").with_label(
                        format!(
                            "Collection '{}' in scope '{}': {}",
                            collection_data.name, scope_data.name, e
                        ),
                        span,
                    )
                })?;

            // Import each index in the collection
            for index_data in &collection_data.indexes {
                // Create the index configuration based on the index type
                match index_data.index_type.as_str() {
                    "value" => {
                        // Create a value index
                        let index_config = couchbase_lite::index::ValueIndexConfiguration::new(
                            couchbase_lite::QueryLanguage::JSON,
                            &index_data.expression,
                            index_data.condition.as_deref(),
                        );

                        // Get the collection and create the index
                        let scope = database
                            .scope(scope_data.name.clone())
                            .map_err(|e| {
                                LabeledError::new("Failed to get scope")
                                    .with_label(format!("Scope error: {}", e), span)
                            })?
                            .ok_or_else(|| {
                                LabeledError::new("Scope not found").with_label(
                                    format!("Scope '{}' does not exist", scope_data.name),
                                    span,
                                )
                            })?;

                        let collection =
                            scope
                                .collection(collection_data.name.clone())
                                .map_err(|e| {
                                    LabeledError::new("Failed to get collection")
                                        .with_label(format!("Collection error: {}", e), span)
                                })?;

                        collection
                            .ok_or_else(|| {
                                LabeledError::new("Collection not found").with_label(
                                    format!(
                                        "Collection '{}' does not exist in scope '{}'",
                                        collection_data.name, scope_data.name
                                    ),
                                    span,
                                )
                            })?
                            .create_index(&index_data.name, &index_config)
                            .map_err(|e| {
                                LabeledError::new("Failed to create index").with_label(
                                    format!("Index '{}' creation error: {}", index_data.name, e),
                                    span,
                                )
                            })?;
                    }
                    "array" => {
                        // Create an array index
                        let index_config_result =
                            couchbase_lite::index::ArrayIndexConfiguration::new(
                                couchbase_lite::QueryLanguage::N1QL,
                                &index_data.expression,
                                index_data.condition.as_deref().unwrap_or(""),
                            );

                        let index_config = index_config_result.map_err(|e| {
                            LabeledError::new("Failed to create array index configuration")
                                .with_label(format!("Configuration error: {}", e), span)
                        })?;

                        // Get the collection and create the array index
                        let scope = database
                            .scope(scope_data.name.clone())
                            .map_err(|e| {
                                LabeledError::new("Failed to get scope")
                                    .with_label(format!("Scope error: {}", e), span)
                            })?
                            .ok_or_else(|| {
                                LabeledError::new("Scope not found").with_label(
                                    format!("Scope '{}' does not exist", scope_data.name),
                                    span,
                                )
                            })?;

                        let collection =
                            scope
                                .collection(collection_data.name.clone())
                                .map_err(|e| {
                                    LabeledError::new("Failed to get collection")
                                        .with_label(format!("Collection error: {}", e), span)
                                })?;

                        collection
                            .ok_or_else(|| {
                                LabeledError::new("Collection not found").with_label(
                                    format!(
                                        "Collection '{}' does not exist in scope '{}'",
                                        collection_data.name, scope_data.name
                                    ),
                                    span,
                                )
                            })?
                            .create_array_index(&index_data.name, &index_config)
                            .map_err(|e| {
                                LabeledError::new("Failed to create array index").with_label(
                                    format!(
                                        "Array index '{}' creation error: {}",
                                        index_data.name, e
                                    ),
                                    span,
                                )
                            })?;
                    }
                    _ => {
                        return Err(LabeledError::new("Unsupported index type").with_label(
                            format!("Index type '{}' is not supported", index_data.index_type),
                            span,
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}
