use crate::sync_ext::LockExt;
use couchbase_lite::index::{ArrayIndexConfiguration, ValueIndexConfiguration};
use nu_protocol::{LabeledError, PipelineData, Span};

use crate::context::CblContext;
use crate::ops::operations::{DatabaseConnection, SuccessFormatter};

/// Index management operations
pub struct IndexOperations;

impl DatabaseConnection for IndexOperations {}

impl IndexOperations {
    /// Create a value index
    pub fn create_index(
        context: &CblContext,
        index_name: String,
        expression: String,
        condition: Option<String>,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = DatabaseConnection::open_database(
            &IndexOperations,
            context,
            db_name,
            db_path,
            encryption_key,
            span,
        )?;
        let (scope_name, collection_name) =
            Self::get_database_scope_collection_names(context, scope, collection)?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found")
                    .with_label("Scope does not exist in database", span)
            })?;

        let collection = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;

        // Create the index configuration
        let index_config = if let Some(cond) = condition {
            // Partial index with WHERE condition
            ValueIndexConfiguration::new(
                couchbase_lite::QueryLanguage::JSON,
                &expression,
                Some(&cond),
            )
        } else {
            // Simple index
            ValueIndexConfiguration::new(couchbase_lite::QueryLanguage::JSON, &expression, None)
        };

        // Create the index
        collection
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist in scope", span)
            })?
            .create_index(&index_name, &index_config)
            .map_err(|e| {
                LabeledError::new("Failed to create index")
                    .with_label(format!("Index creation error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_name("Index", &index_name, span))
    }

    /// Create an array index
    pub fn create_array_index(
        context: &CblContext,
        index_name: String,
        path: String,
        condition: Option<String>,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = DatabaseConnection::open_database(
            &IndexOperations,
            context,
            db_name,
            db_path,
            encryption_key,
            span,
        )?;
        let (scope_name, collection_name) =
            Self::get_database_scope_collection_names(context, scope, collection)?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found")
                    .with_label("Scope does not exist in database", span)
            })?;

        let collection = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;

        // Create the array index configuration
        let index_config_result = if let Some(cond) = condition {
            ArrayIndexConfiguration::new(couchbase_lite::QueryLanguage::N1QL, &path, &cond)
        } else {
            ArrayIndexConfiguration::new(couchbase_lite::QueryLanguage::N1QL, &path, "")
        };

        let index_config = index_config_result.map_err(|e| {
            LabeledError::new("Failed to create array index configuration")
                .with_label(format!("Configuration error: {}", e), span)
        })?;

        // Create the array index
        collection
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist in scope", span)
            })?
            .create_array_index(&index_name, &index_config)
            .map_err(|e| {
                LabeledError::new("Failed to create array index")
                    .with_label(format!("Array index creation error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_name(
            "Array index",
            &index_name,
            span,
        ))
    }

    /// List all indexes in the current collection
    pub fn list_indexes(
        context: &CblContext,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = DatabaseConnection::open_database(
            &IndexOperations,
            context,
            db_name,
            db_path,
            encryption_key,
            span,
        )?;
        let (scope_name, collection_name) =
            Self::get_database_scope_collection_names(context, scope, collection)?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found")
                    .with_label("Scope does not exist in database", span)
            })?;

        let collection = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;

        // Get index names
        let index_names = collection
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist in scope", span)
            })?
            .get_index_names()
            .map_err(|e| {
                LabeledError::new("Failed to get index names")
                    .with_label(format!("Index listing error: {}", e), span)
            })?;

        if index_names.count() == 0 {
            return Ok(SuccessFormatter::simple("No indexes found", span));
        }

        // Convert to Nushell values
        let mut records = Vec::new();
        for name_value in &index_names {
            let name = name_value.as_string().unwrap_or("unknown");
            let record: Vec<(String, nu_protocol::Value)> =
                vec![("name".to_string(), nu_protocol::Value::string(name, span))];
            records.push(nu_protocol::Value::record(
                nu_protocol::Record::from_iter(record),
                span,
            ));
        }

        Ok(PipelineData::Value(
            nu_protocol::Value::list(records, span),
            None,
        ))
    }

    /// Get information about a specific index
    pub fn get_index(
        context: &CblContext,
        index_name: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = DatabaseConnection::open_database(
            &IndexOperations,
            context,
            db_name,
            db_path,
            encryption_key,
            span,
        )?;
        let (scope_name, collection_name) =
            Self::get_database_scope_collection_names(context, scope, collection)?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found")
                    .with_label("Scope does not exist in database", span)
            })?;

        let collection = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;

        // Get the index
        let index = collection
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist in scope", span)
            })?
            .get_index(&index_name)
            .map_err(|e| {
                LabeledError::new("Failed to get index")
                    .with_label(format!("Index not found: {}", e), span)
            })?;

        // Create record with index information
        let record: Vec<(String, nu_protocol::Value)> = vec![
            (
                "name".to_string(),
                nu_protocol::Value::string(index.name(), span),
            ),
            (
                "collection".to_string(),
                nu_protocol::Value::string(index.collection().full_name(), span),
            ),
        ];

        Ok(PipelineData::Value(
            nu_protocol::Value::record(nu_protocol::Record::from_iter(record), span),
            None,
        ))
    }

    /// Delete an index
    pub fn delete_index(
        context: &CblContext,
        index_name: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = DatabaseConnection::open_database(
            &IndexOperations,
            context,
            db_name,
            db_path,
            encryption_key,
            span,
        )?;
        let (scope_name, collection_name) =
            Self::get_database_scope_collection_names(context, scope, collection)?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found")
                    .with_label("Scope does not exist in database", span)
            })?;

        let collection = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;

        // Delete the index
        collection
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist in scope", span)
            })?
            .delete_index(&index_name)
            .map_err(|e| {
                LabeledError::new("Failed to delete index")
                    .with_label(format!("Index deletion error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_name("Index", &index_name, span))
    }

    /// Validate index name format
    pub fn validate_index_name(name: &str) -> Result<(), LabeledError> {
        if name.trim().is_empty() {
            return Err(LabeledError::new("Index name cannot be empty"));
        }

        if name.len() > 255 {
            return Err(LabeledError::new(
                "Index name too long (max 255 characters)",
            ));
        }

        // Check for valid characters (alphanumeric, underscore, hyphen)
        if !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            return Err(LabeledError::new(
                "Index name can only contain alphanumeric characters, underscores, and hyphens",
            ));
        }

        Ok(())
    }

    /// Validate index expression
    pub fn validate_index_expression(expression: &str) -> Result<(), LabeledError> {
        if expression.trim().is_empty() {
            return Err(LabeledError::new("Index expression cannot be empty"));
        }

        // Basic validation - ensure it doesn't contain dangerous operations
        let dangerous_patterns = ["DROP", "DELETE", "UPDATE", "INSERT"];
        let upper_expr = expression.to_uppercase();

        for pattern in &dangerous_patterns {
            if upper_expr.contains(pattern) {
                return Err(LabeledError::new(format!(
                    "Index expression cannot contain '{}' operations",
                    pattern
                )));
            }
        }

        Ok(())
    }

    /// Get scope and collection names from context with parameter fallbacks
    fn get_database_scope_collection_names(
        context: &CblContext,
        scope: Option<String>,
        collection: Option<String>,
    ) -> Result<(String, String), LabeledError> {
        let (context_scope, context_collection) = Self::get_scope_collection_from_context(context)?;
        let scope_name =
            scope.unwrap_or_else(|| context_scope.unwrap_or_else(|| "_default".to_string()));
        let collection_name = collection
            .unwrap_or_else(|| context_collection.unwrap_or_else(|| "_default".to_string()));
        Ok((scope_name, collection_name))
    }

    /// Get scope and collection names from context
    fn get_scope_collection(context: &CblContext) -> Result<(String, String), LabeledError> {
        let (scope_name, collection_name) = Self::get_scope_collection_from_context(context)?;
        let scope_name = scope_name.unwrap_or_else(|| "_default".to_string());
        let collection_name = collection_name.unwrap_or_else(|| "_default".to_string());
        Ok((scope_name, collection_name))
    }

    /// Get scope and collection names from context, returning Option values
    fn get_scope_collection_from_context(
        context: &CblContext,
    ) -> Result<(Option<String>, Option<String>), LabeledError> {
        let (scope_name, collection_name) = {
            if let Some(active_db_name) = &context.get_active() {
                if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                    let scope = db_info.active_scope.lock_or_recover().clone();
                    let collection = db_info.active_collection.lock_or_recover().clone();
                    (scope, collection)
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        };
        Ok((scope_name, collection_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::CblContext;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_validate_empty_index_name() {
        let result = IndexOperations::validate_index_name("");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_index_name_too_long() {
        let long_name = "a".repeat(256);
        let result = IndexOperations::validate_index_name(&long_name);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_index_name_invalid_chars() {
        let result = IndexOperations::validate_index_name("test index with spaces");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_index_name_valid() {
        let result = IndexOperations::validate_index_name("valid_index-123");
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_index_expression_empty() {
        let result = IndexOperations::validate_index_expression("");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_index_expression_dangerous() {
        let result = IndexOperations::validate_index_expression("DROP TABLE users");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_index_expression_valid() {
        let result = IndexOperations::validate_index_expression("name");
        assert!(result.is_ok());
    }

    #[test]
    fn test_create_index_requires_context() {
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

        let result = IndexOperations::create_index(
            &context,
            "test_index".to_string(),
            "field".to_string(),
            None,
            None, // db_name
            None, // db_path
            None, // encryption_key
            None, // scope
            None, // collection
            Span::unknown(),
        );

        assert!(result.is_err());
        // Should fail because no active database is set
    }
}
