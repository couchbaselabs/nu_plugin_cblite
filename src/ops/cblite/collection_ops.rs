//! Collection management operations for CouchbaseLite plugin
//!
//! This module handles operations related to creating and deleting collections
//! within database scopes.

use crate::sync_ext::LockExt;
use nu_protocol::{LabeledError, PipelineData, Span, Value};

use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;

/// Collection management operations
pub struct CollectionOperations;

impl CollectionOperations {
    /// Create a new collection in the specified scope
    pub fn create_collection(
        context: &CblContext,
        scope_name: String,
        collection_name: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Get active database
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <name>' to select a database", span)
        })?;

        // Create the collection in the scope
        database
            .create_collection(collection_name.clone(), scope_name.clone())
            .map_err(|e| {
                LabeledError::new("Failed to create collection")
                    .with_label(format!("Collection creation error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_details(
            "Collection",
            &format!("'{}' in scope '{}'", collection_name, scope_name),
            span,
        ))
    }

    /// Delete a collection from the specified scope
    pub fn delete_collection(
        context: &CblContext,
        scope_name: String,
        collection_name: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Get active database
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <name>' to select a database", span)
        })?;

        // Delete the collection from the scope
        database
            .delete_collection(collection_name.clone(), scope_name.clone())
            .map_err(|e| {
                LabeledError::new("Failed to delete collection")
                    .with_label(format!("Collection deletion error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_details(
            "Collection",
            &format!("'{}' from scope '{}'", collection_name, scope_name),
            span,
        ))
    }

    /// List all collections in the current scope
    pub fn list_collections(
        context: &CblContext,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Get active database and scope
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <name>' to select a database", span)
        })?;

        // Get current scope from context
        let scope_name = {
            if let Some(active_db_name) = &context.get_active() {
                if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                    db_info.active_scope.lock_or_recover().clone()
                } else {
                    None
                }
            } else {
                None
            }
        };

        let scope_name = scope_name.ok_or_else(|| {
            LabeledError::new("No active scope")
                .with_label("Use 'cbl-cbm scope <name>' to set a scope", span)
        })?;

        // Get scope and list collections
        let scope_opt = database.scope(scope_name.clone()).map_err(|e| {
            LabeledError::new("Failed to get scope").with_label(format!("Scope error: {}", e), span)
        })?;

        let scope = scope_opt.ok_or_else(|| {
            LabeledError::new("Scope not found")
                .with_label("The scope does not exist in this database", span)
        })?;
        let collections = scope.collection_names().map_err(|e| {
            LabeledError::new("Failed to get collections")
                .with_label(format!("Collection listing error: {}", e), span)
        })?;

        if collections.is_empty() {
            return Ok(SuccessFormatter::simple(
                "No collections found in current scope",
                span,
            ));
        }

        // Convert to Nushell values
        let mut records = Vec::new();
        for name_value in collections {
            let name = name_value.as_str();
            let record: Vec<(String, nu_protocol::Value)> = vec![
                ("name".to_string(), nu_protocol::Value::string(name, span)),
                (
                    "scope".to_string(),
                    nu_protocol::Value::string(scope_name.clone(), span),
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

    /// Validate that a collection exists in the specified scope
    pub fn validate_collection_exists(
        context: &CblContext,
        scope_name: &str,
        collection_name: &str,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <name>' to select a database", span)
        })?;

        let scope_opt = database.scope(scope_name.to_string()).map_err(|e| {
            LabeledError::new("Failed to get scope").with_label(format!("Scope error: {}", e), span)
        })?;

        let scope = scope_opt.ok_or_else(|| {
            LabeledError::new("Scope not found")
                .with_label("The scope does not exist in this database", span)
        })?;

        // Try to get the collection - this will fail if it doesn't exist
        let collection = scope.collection(collection_name.to_string()).map_err(|e| {
            LabeledError::new("Collection not found").with_label(
                format!(
                    "Collection '{}' does not exist in scope '{}': {}",
                    collection_name, scope_name, e
                ),
                span,
            )
        });

        match collection {
            Ok(_) => Ok(PipelineData::Value(Value::bool(true, span), None)),
            Err(_) => Ok(PipelineData::Value(Value::bool(false, span), None)),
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
    fn test_create_collection_requires_database() {
        let context = CblContext::new(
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

        let result = CollectionOperations::create_collection(
            &context,
            "test_scope".to_string(),
            "test_collection".to_string(),
            Span::unknown(),
        );

        assert!(result.is_err());
        // Should fail because no active database is set
    }
}
