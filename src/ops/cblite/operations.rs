//! Common operations and utilities for CouchbaseLite plugin
//!
//! This module provides shared functionality and traits used across different
//! operation modules to reduce code duplication and improve maintainability.

use couchbase_lite::{Database, DatabaseConfiguration, EncryptionAlgorithm, EncryptionKey};
use nu_plugin::EngineInterface;
use nu_protocol::{LabeledError, PipelineData, Span, Value};
use std::path::Path;
use couchbase_lite::collection::Collection;
use couchbase_lite::scope::Scope;
use crate::context::CblContext;

/// Trait for operations that require database context validation
pub trait DatabaseOperation {
    /// Validate that an active database is available
    fn validate_active_database(&self, context: &CblContext, span: Span) -> Result<Database, LabeledError> {
        context.get_active_database()
            .ok_or_else(|| LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <database>' to select a database", span))
    }
}

/// Trait for operations that require scope and collection context
pub trait CollectionOperation: DatabaseOperation {
    /// Get the current scope and collection names from context
    fn get_scope_collection(&self, context: &CblContext) -> Result<(String, String), LabeledError> {
        let (scope_name, collection_name) = {
            if let Some(active_db_name) = &context.get_active() {
                if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                    let scope = db_info.active_scope.lock().unwrap().clone();
                    let collection = db_info.active_collection.lock().unwrap().clone();
                    (scope, collection)
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        };

        let scope_name = scope_name.unwrap_or_else(|| "_default".to_string());
        let collection_name = collection_name.unwrap_or_else(|| "_default".to_string());

        Ok((scope_name, collection_name))
    }

    /// Get database, scope, and collection for operations that need all three
    fn get_database_scope_collection(&self, context: &CblContext, span: Span) -> Result<(Database, String, String), LabeledError> {
        let database = self.validate_active_database(context, span)?;
        let (scope_name, collection_name) = self.get_scope_collection(context)?;

        Ok((database, scope_name, collection_name))
    }
}

/// Trait for operations that need to convert between Nushell and JSON values
pub trait ValueConversion {
    /// Convert a Nushell Value to JSON for document storage
    fn value_to_json(&self, engine: &EngineInterface, value: &Value, span: Span) -> Result<serde_json::Value, LabeledError> {
        let json_value = crate::commands::utils::value_to_json_value(engine, value, span, false);
        let json_string = nu_json::to_string(&json_value)
            .map_err(|e| LabeledError::new("Failed to convert data to JSON")
                .with_label(format!("JSON conversion error: {}", e), span))?;

        serde_json::from_str(&json_string)
            .map_err(|e| LabeledError::new("Invalid JSON data")
                .with_label(format!("JSON parse error: {}", e), span))
    }

    /// Convert JSON string to Nushell Value for results
    fn json_to_value(&self, json: &str, span: Span) -> Result<Value, LabeledError> {
        crate::commands::utils::convert_string_to_value(json, span)
            .map_err(|e| LabeledError::new("Failed to convert JSON to Value")
                .with_label(format!("JSON conversion error: {}", e), span))
    }
}

/// Trait for operations that need to open databases with various parameter combinations
pub trait DatabaseConnection {
    /// Open a database using the standard pattern used throughout the application
    ///
    /// This function implements the default database opening logic that handles:
    /// 1. Opening a database with explicit name and path parameters
    /// 2. Opening a database with just a name (from registered databases)
    /// 3. Using the active database from context
    ///
    /// Returns a Database instance or an error if no valid database can be opened.
    fn open_database(
        &self,
        context: &CblContext,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        span: Span,
    ) -> Result<Database, LabeledError> {
        let database = if let (Some(name), Some(path)) = (db_name.clone(), db_path.clone()) {
            // Open database with explicit name and path
            #[cfg(feature = "enterprise")]
            let encryption_key = if let Some(key) = encryption_key {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {None};

            let db_path_obj = Path::new(&path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                #[cfg(feature = "enterprise")]
                encryption_key,
                #[cfg(not(feature = "enterprise"))]
                encryption_key: None,
            };
            Database::open(&name, Some(config))
                .map_err(|e| LabeledError::new("Failed to open specified database")
                    .with_label(format!("Database error: {}", e), span))?
        } else if let Some(name) = db_name {
            // Open database with name from registered databases
            let db_info = context.get_registered_databases().get(name.as_str())
                .ok_or_else(|| LabeledError::new("Database not found in registered databases")
                    .with_label(format!("Database '{}' is not registered. Use 'cbl-cbm register' to register it.", name), span))?;
            let path = db_info.path.clone();
            let registered_encryption_key = db_info.encryption_key.clone();

            #[cfg(feature = "enterprise")]
            let encryption_key = if let Some(key) = registered_encryption_key {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {None};

            let db_path_obj = Path::new(&path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                #[cfg(feature = "enterprise")]
                encryption_key,
                #[cfg(not(feature = "enterprise"))]
                encryption_key: None,
            };
            Database::open(&name, Some(config))
                .map_err(|e| LabeledError::new("Failed to open specified database")
                    .with_label(format!("Database error: {}", e), span))?
        } else {
            // Use context database
            context.get_active_database()
                .ok_or_else(|| LabeledError::new("No active database in context")
                    .with_label("Provide database parameters or use 'cbl-cbm use <database>' to select a database", span))?
        };

        Ok(database)
    }

    /// Get database, scope, and collection with optional parameters that take precedence over context
    fn get_database_scope_collection_names_with_params(
        &self,
        context: &CblContext,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<(couchbase_lite::Database, String, String), LabeledError> {
        let database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) = Self::get_scope_collection(context)?.clone();

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };

        Ok((database, scope_name, collection_name))
    }
    
    /// Get scope and collection names from context
    fn get_scope_collection(context: &CblContext) -> Result<(String, String), LabeledError> {
        let (scope_name, collection_name) = {
            if let Some(active_db_name) = &context.get_active() {
                if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                    let scope = db_info.active_scope.lock().unwrap().clone();
                    let collection = db_info.active_collection.lock().unwrap().clone();
                    (scope, collection)
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        };

        let scope_name = scope_name.unwrap_or_else(|| "_default".to_string());
        let collection_name = collection_name.unwrap_or_else(|| "_default".to_string());

        Ok((scope_name, collection_name))
    }
}

/// Common error handling utilities
pub struct ErrorHandler;

impl ErrorHandler {
    /// Create a database-related error
    pub fn database_error(message: &str, span: Span) -> LabeledError {
        LabeledError::new(message).with_label("Database operation failed", span)
    }

    /// Create a scope-related error
    pub fn scope_error(message: &str, span: Span) -> LabeledError {
        LabeledError::new(message).with_label("Scope operation failed", span)
    }

    /// Create a collection-related error
    pub fn collection_error(message: &str, span: Span) -> LabeledError {
        LabeledError::new(message).with_label("Collection operation failed", span)
    }

    /// Create a document-related error
    pub fn document_error(message: &str, span: Span) -> LabeledError {
        LabeledError::new(message).with_label("Document operation failed", span)
    }
}

/// Common success message formatting
pub struct SuccessFormatter;

impl SuccessFormatter {
    /// Format a simple success message
    pub fn simple(message: &str, span: Span) -> PipelineData {
        PipelineData::Value(Value::string(message.to_string(), span), None)
    }

    /// Format a success message with a name
    pub fn with_name(operation: &str, name: &str, span: Span) -> PipelineData {
        Self::simple(&format!("{} '{}' completed successfully", operation, name), span)
    }

    /// Format a success message with operation and details
    pub fn with_details(operation: &str, details: &str, span: Span) -> PipelineData {
        Self::simple(&format!("{} '{}' completed successfully", operation, details), span)
    }
}

impl DatabaseOperation for crate::CouchbaseLitePlugin {}
impl CollectionOperation for crate::CouchbaseLitePlugin {}
impl ValueConversion for crate::CouchbaseLitePlugin {}
impl DatabaseConnection for crate::CouchbaseLitePlugin {}
