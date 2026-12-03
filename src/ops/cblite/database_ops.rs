//! Database management operations for CouchbaseLite plugin
//!
//! This module handles all database-related operations including registration,
//! unregistration, listing, and switching between databases.

use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;
use nu_protocol::{LabeledError, PipelineData, Span};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Database management operations
pub struct DatabaseOperations;

impl DatabaseOperations {
    /// Register a new database with the plugin
    pub fn register_database(
        context: &mut CblContext,
        name: String,
        path: String,
        encryption_key: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let db_info = crate::database_info::DatabaseInfo::new(name.clone(), path, encryption_key);
        context.register_database(name.clone(), db_info);

        Ok(SuccessFormatter::with_name("Database", &name, span))
    }

    /// Unregister a database from the plugin
    pub fn unregister_database(
        context: &mut CblContext,
        name: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        if context.unregister_database(&name) {
            Ok(SuccessFormatter::with_name("Database", &name, span))
        } else {
            Err(LabeledError::new("Database not found").with_label("Database not registered", span))
        }
    }

    /// List all registered databases
    pub fn list_databases(context: &CblContext, span: Span) -> Result<PipelineData, LabeledError> {
        if context.get_registered_databases().is_empty() {
            return Ok(SuccessFormatter::simple("No databases registered", span));
        }

        let mut records = Vec::new();
        for (name, db_info) in context.get_registered_databases() {
            let record: Vec<(String, nu_protocol::Value)> = vec![
                (
                    "type".to_string(),
                    nu_protocol::Value::string("Database", span),
                ),
                (
                    "name".to_string(),
                    nu_protocol::Value::string(name.clone(), span),
                ),
                (
                    "endpoint".to_string(),
                    nu_protocol::Value::string(db_info.path.clone(), span),
                ),
                (
                    "active".to_string(),
                    nu_protocol::Value::bool(context.get_active().as_ref() == Some(name), span),
                ),
                (
                    "encrypted".to_string(),
                    nu_protocol::Value::bool(db_info.encryption_key.is_some(), span),
                ),
            ];
            records.push(nu_protocol::Value::record(
                nu_protocol::Record::from_iter(record),
                span,
            ));
        }
        for (name, sync_info) in context.get_registered_public_syncs() {
            let record: Vec<(String, nu_protocol::Value)> = vec![
                ("type".to_string(), nu_protocol::Value::string("Sync", span)),
                ("public".to_string(), nu_protocol::Value::bool(true, span)),
                (
                    "name".to_string(),
                    nu_protocol::Value::string(name.clone(), span),
                ),
                (
                    "endpoint".to_string(),
                    nu_protocol::Value::string(sync_info.endpoint.clone(), span),
                ),
            ];
            records.push(nu_protocol::Value::record(
                nu_protocol::Record::from_iter(record),
                span,
            ));
        }
        for (name, sync_info) in context.get_registered_admin_syncs() {
            let record: Vec<(String, nu_protocol::Value)> = vec![
                ("type".to_string(), nu_protocol::Value::string("Sync", span)),
                ("public".to_string(), nu_protocol::Value::bool(false, span)),
                (
                    "name".to_string(),
                    nu_protocol::Value::string(name.clone(), span),
                ),
                (
                    "endpoint".to_string(),
                    nu_protocol::Value::string(sync_info.endpoint.clone(), span),
                ),
            ];
            records.push(nu_protocol::Value::record(
                nu_protocol::Record::from_iter(record),
                span,
            ));
        }
        Ok(nu_protocol::PipelineData::Value(
            nu_protocol::Value::list(records, span),
            None,
        ))
    }

    /// Check if a database exists
    pub fn database_exists(
        name: String,
        directory: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let directory = directory.unwrap_or_else(|| ".".to_string());

        // For now, we'll use a simple file system check
        let db_path = std::path::Path::new(&directory).join(format!("{}.cblite2", name));
        let exists = db_path.exists();

        Ok(nu_protocol::PipelineData::Value(
            nu_protocol::Value::bool(exists, span),
            None,
        ))
    }

    /// Copy a database to a new location (simplified implementation)
    pub fn copy_database(
        from_path: String,
        to_name: String,
        directory: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let directory = directory.unwrap_or_else(|| ".".to_string());

        // For now, we'll use file system operations
        let from_db_path = std::path::Path::new(&from_path);
        let to_db_path = std::path::Path::new(&directory).join(format!("{}.cblite2", to_name));

        if !from_db_path.exists() {
            return Err(LabeledError::new("Source database not found")
                .with_label(format!("Database '{}' does not exist", from_path), span));
        }

        // Use system copy command
        let output = std::process::Command::new("cp")
            .arg("-r")
            .arg(from_db_path)
            .arg(to_db_path)
            .output()
            .map_err(|e| {
                LabeledError::new("Failed to copy database")
                    .with_label(format!("Copy error: {}", e), span)
            })?;

        if output.status.success() {
            Ok(nu_protocol::PipelineData::Value(
                nu_protocol::Value::string(format!("Database copied to '{}'", to_name), span),
                None,
            ))
        } else {
            Err(LabeledError::new("Failed to copy database")
                .with_label("Copy command failed", span))
        }
    }

    /// Delete a database file
    pub fn delete_database(
        name: String,
        directory: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let directory = directory.unwrap_or_else(|| ".".to_string());

        // Let Couchbase Lite delete it: unlike removing the folder, it refuses (instead of pulling
        // the files from under a connection) when the database is still open somewhere.
        match couchbase_lite::Database::delete_file(&name, &directory) {
            Ok(true) => Ok(nu_protocol::PipelineData::Value(
                nu_protocol::Value::string(format!("Database '{}' deleted", name), span),
                None,
            )),
            Ok(false) => Ok(nu_protocol::PipelineData::Value(
                nu_protocol::Value::string(format!("Database '{}' not found", name), span),
                None,
            )),
            Err(e) => Err(LabeledError::new("Failed to delete database").with_label(
                format!("Delete error: {} (is the database still open?)", e),
                span,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::CblContext;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_register_database() {
        let mut context = CblContext::new(
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(false)),
            None,
            None,
        );

        let result = DatabaseOperations::register_database(
            &mut context,
            "test_db".to_string(),
            "/tmp/test".to_string(),
            None,
            Span::unknown(),
        );

        assert!(result.is_ok());
        // Additional assertions would require more test setup
    }
}
