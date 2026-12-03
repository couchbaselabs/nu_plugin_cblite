//! Query operations for CouchbaseLite plugin
//!
//! This module handles N1QL query execution, including context substitution,
//! result processing, and query optimization features like EXPLAIN.

use couchbase_lite::FleeceReference;
use nu_protocol::{LabeledError, PipelineData, Span};

use crate::context::CblContext;
use crate::ops::operations::{DatabaseConnection, SuccessFormatter};

/// Query execution operations
pub struct QueryOperations;

impl DatabaseConnection for QueryOperations {}

impl QueryOperations {
    /// Execute a N1QL query with optional limit and explain
    pub fn execute_query(
        context: &CblContext,
        query_str: String,
        limit: Option<i64>,
        explain: bool,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Validate active database
        let database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <database>' to select a database", span)
        })?;

        // Prepare the final query with context substitution and limit
        let mut final_query =
            crate::commands::utils::substitute_context_placeholders(&query_str, context);

        if let Some(l) = limit {
            if !final_query.to_uppercase().contains("LIMIT") {
                final_query.push_str(&format!(" LIMIT {}", l));
            }
        }

        if explain {
            final_query = format!("EXPLAIN {}", final_query);
        }

        // Create and execute the query
        let query = couchbase_lite::Query::new(
            &database,
            couchbase_lite::QueryLanguage::N1QL,
            &final_query,
        )
        .map_err(|e| {
            LabeledError::new("Query creation failed")
                .with_label(format!("Query error: {}", e), span)
        })?;

        let result_set = query.execute().map_err(|e| {
            LabeledError::new("Query execution failed")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Process results
        Self::process_query_results(result_set, explain, span)
    }

    /// Execute a N1QL query with optional database parameters that take precedence over context
    pub fn execute_query_with_params(
        context: &CblContext,
        query_str: String,
        limit: Option<i64>,
        explain: bool,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        Self::execute_query_with_bindings(
            context,
            query_str,
            limit,
            explain,
            db_name,
            db_path,
            _encryption_key,
            scope,
            collection,
            None,
            span,
        )
    }

    /// Runs a query whose `$name` placeholders are bound from `bindings` (a record). Values that
    /// don't fit in the query text, such as a vector of hundreds of floats, go here.
    pub fn execute_query_with_bindings(
        context: &CblContext,
        query_str: String,
        limit: Option<i64>,
        explain: bool,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        bindings: Option<&nu_protocol::Record>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Determine which database to use. Delegate to DatabaseConnection::open_database
        // so that a name-only lookup resolves the registered path rather than falling
        // back to the (potentially stale) active context handle.
        let database = DatabaseConnection::open_database(
            &QueryOperations,
            context,
            db_name,
            db_path,
            _encryption_key,
            span,
        )?;

        // Prepare the final query with context substitution and limit
        let mut final_query =
            crate::commands::utils::substitute_context_placeholders(&query_str, context);

        // Override scope and collection if provided
        if let Some(scope_val) = scope {
            // Replace scope in query if specified
            final_query = final_query.replace("_default", &scope_val);
        }
        if let Some(collection_val) = collection {
            // Replace collection in query if specified
            final_query = final_query.replace("_default", &collection_val);
        }

        if let Some(l) = limit {
            if !final_query.to_uppercase().contains("LIMIT") {
                final_query.push_str(&format!(" LIMIT {}", l));
            }
        }

        if explain {
            final_query = format!("EXPLAIN {}", final_query);
        }

        // Create and execute the query
        let mut query = couchbase_lite::Query::new(
            &database,
            couchbase_lite::QueryLanguage::N1QL,
            &final_query,
        )
        .map_err(|e| {
            LabeledError::new("Query creation failed")
                .with_label(format!("Query error: {}", e), span)
        })?;

        if let Some(bindings) = bindings {
            let parameters = crate::fleece_nu::record_to_dict(bindings, span).map_err(|e| {
                LabeledError::new("Invalid query parameters").with_label(e.to_string(), span)
            })?;
            query.set_parameters(&parameters);
        }

        let result_set = query.execute().map_err(|e| {
            LabeledError::new("Query execution failed")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Process results
        Self::process_query_results(result_set, explain, span)
    }

    /// Process query results into appropriate Nushell format
    fn process_query_results(
        mut result_set: couchbase_lite::ResultSet,
        explain: bool,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut records = Vec::new();

        while let Some(result) = result_set.next_row() {
            if explain {
                // For EXPLAIN queries, return the raw string
                let explain_result = result.as_dict().to_json();
                records.push(nu_protocol::Value::string(explain_result, span));
            } else {
                // For regular queries, parse the JSON result and convert to Nushell value
                records.push(crate::fleece_nu::fleece_to_nu(
                    result.as_dict().as_value(),
                    span,
                ));
            }
        }

        if records.is_empty() {
            Ok(SuccessFormatter::simple("No results", span))
        } else if records.len() == 1 && !explain {
            // If single result and not an explain query, return the record directly
            Ok(PipelineData::Value(
                records.into_iter().next().unwrap(),
                None,
            ))
        } else {
            Ok(PipelineData::Value(
                nu_protocol::Value::list(records, span),
                None,
            ))
        }
    }

    /// Validate query syntax (basic validation)
    pub fn validate_query(query: &str) -> Result<(), LabeledError> {
        if query.trim().is_empty() {
            return Err(LabeledError::new("Query cannot be empty"));
        }

        // Basic validation - ensure it contains valid SQL keywords
        let upper_query = query.to_uppercase();
        let has_select = upper_query.contains("SELECT");
        let has_from = upper_query.contains("FROM");

        if has_select && !has_from {
            return Err(LabeledError::new("SELECT queries must include FROM clause"));
        }

        Ok(())
    }

    /// Optimize query by adding appropriate indexes if possible
    pub fn optimize_query(query: &str, _context: &CblContext) -> String {
        // This is a placeholder for future query optimization logic
        // Could analyze query patterns and suggest index creation
        query.to_string()
    }

    /// Get query execution plan (metadata about how query will be executed)
    pub fn explain_query(
        context: &CblContext,
        query_str: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Use the same execution logic but with explain=true
        Self::execute_query(context, query_str, None, true, span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::CblContext;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_validate_empty_query() {
        let result = QueryOperations::validate_query("");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_select_without_from() {
        let result = QueryOperations::validate_query("SELECT 1");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_valid_query() {
        let result = QueryOperations::validate_query("SELECT * FROM documents");
        assert!(result.is_ok());
    }

    #[test]
    fn test_execute_query_requires_database() {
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

        let result = QueryOperations::execute_query(
            &context,
            "SELECT * FROM test".to_string(),
            None,
            false,
            Span::unknown(),
        );

        assert!(result.is_err());
        // Should fail because no active database is set
    }
}
