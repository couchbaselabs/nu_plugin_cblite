//! Full-Text Search (FTS) operations for Couchbase Lite plugin

use crate::context::CblContext;
use crate::ops::operations::DatabaseConnection;
use couchbase_lite::index::FullTextIndexConfiguration;
use nu_protocol::{LabeledError, PipelineData, Span, Value};

/// Which database a command works on: the flags, else the active database.
#[derive(Default, Clone)]
pub struct DbSelect {
    pub name: Option<String>,
    pub path: Option<String>,
    pub key: Option<String>,
}

pub struct FtsIndexOperation;

impl DatabaseConnection for FtsIndexOperation {}

impl FtsIndexOperation {
    pub fn new() -> Self {
        Self {}
    }

    /// Create a full-text search index on the given expressions.
    ///
    /// `expressions` is a comma-delimited list of property paths (N1QL syntax).
    /// `language` is an optional ISO-639 code that enables stemming/stop-words.
    pub fn create_index(
        context: &CblContext,
        index_name: &str,
        expressions: &[String],
        db: &DbSelect,
        scope: Option<&str>,
        collection: Option<&str>,
        language: Option<&str>,
        ignore_accents: bool,
        span: Span,
    ) -> Result<String, LabeledError> {
        // The scope and collection come from the flags, then from the context (like the other commands)
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db.name.clone(),
                db.path.clone(),
                db.key.clone(),
                scope.map(str::to_string),
                collection.map(str::to_string),
                span,
            )?;

        let scope_obj = database
            .scope(scope_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Scope '{}' not found", scope_name))
                    .with_label("Scope does not exist", span)
            })?;

        let collection_obj = scope_obj
            .collection(collection_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Collection '{}' not found", collection_name))
                    .with_label("Collection does not exist", span)
            })?;

        // Join expressions with comma for N1QL syntax
        let expr_str = expressions.join(", ");

        let config = FullTextIndexConfiguration::new(
            couchbase_lite::QueryLanguage::N1QL,
            &expr_str,
            ignore_accents,
            language,
            None,
        )
        .map_err(|e| {
            LabeledError::new("Failed to build FTS index configuration")
                .with_label(format!("Configuration error: {}", e), span)
        })?;

        collection_obj
            .create_full_text_index(index_name, &config)
            .map_err(|e| {
                LabeledError::new("Failed to create FTS index")
                    .with_label(format!("Index creation error: {}", e), span)
            })?;

        Ok(format!(
            "FTS index '{}' created on '{}.{}'",
            index_name, scope_name, collection_name
        ))
    }

    /// List all indexes in the current collection (includes FTS and value indexes).
    pub fn list_indexes(
        &self,
        context: &CblContext,
        db: &DbSelect,
        scope: Option<&str>,
        collection: Option<&str>,
        span: Span,
    ) -> Result<Value, LabeledError> {
        // The scope and collection come from the flags, then from the context (like the other commands)
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db.name.clone(),
                db.path.clone(),
                db.key.clone(),
                scope.map(str::to_string),
                collection.map(str::to_string),
                span,
            )?;

        let scope_obj = database
            .scope(scope_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Scope '{}' not found", scope_name))
                    .with_label("Scope does not exist", span)
            })?;

        let collection_obj = scope_obj
            .collection(collection_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Collection '{}' not found", collection_name))
                    .with_label("Collection does not exist", span)
            })?;

        let index_names = collection_obj.get_index_names().map_err(|e| {
            LabeledError::new("Failed to list indexes")
                .with_label(format!("Index listing error: {}", e), span)
        })?;

        let mut records = Vec::new();
        for name_value in &index_names {
            let name = name_value
                .as_string()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let record = nu_protocol::Record::from_iter(vec![(
                "name".to_string(),
                Value::string(name, span),
            )]);
            records.push(Value::record(record, span));
        }

        Ok(Value::list(records, span))
    }

    /// Delete an index by name.
    pub fn delete_index(
        &self,
        context: &CblContext,
        index_name: &str,
        db: &DbSelect,
        scope: Option<&str>,
        collection: Option<&str>,
        span: Span,
    ) -> Result<String, LabeledError> {
        // The scope and collection come from the flags, then from the context (like the other commands)
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db.name.clone(),
                db.path.clone(),
                db.key.clone(),
                scope.map(str::to_string),
                collection.map(str::to_string),
                span,
            )?;

        let scope_obj = database
            .scope(scope_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Scope '{}' not found", scope_name))
                    .with_label("Scope does not exist", span)
            })?;

        let collection_obj = scope_obj
            .collection(collection_name.to_string())
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {}", e), span)
            })?
            .ok_or_else(|| {
                LabeledError::new(format!("Collection '{}' not found", collection_name))
                    .with_label("Collection does not exist", span)
            })?;

        collection_obj.delete_index(index_name).map_err(|e| {
            LabeledError::new(format!("Failed to delete index '{}'", index_name))
                .with_label(format!("Index deletion error: {}", e), span)
        })?;

        Ok(format!("Index '{}' deleted successfully", index_name))
    }
}

/// FTS search operation handler
pub struct FtsSearchOperation;

impl DatabaseConnection for FtsSearchOperation {}

impl FtsSearchOperation {
    pub fn new() -> Self {
        Self {}
    }

    /// Execute a full-text search using a MATCH() N1QL query.
    ///
    /// The `index_name` must refer to an existing FTS index. The `query` string
    /// is passed directly to the MATCH() function.
    pub fn search(
        &self,
        context: &CblContext,
        index_name: &str,
        query: &str,
        db: &DbSelect,
        scope: Option<&str>,
        collection: Option<&str>,
        limit: usize,
        offset: usize,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // The scope and collection come from the flags, then from the context (like the other commands)
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db.name.clone(),
                db.path.clone(),
                db.key.clone(),
                scope.map(str::to_string),
                collection.map(str::to_string),
                span,
            )?;

        // Escape single quotes in the query string
        let safe_query = query.replace('\'', "''");

        let n1ql = format!(
            "SELECT META(d).id AS id, RANK(`{index}`) AS rank, d AS doc \
             FROM `{scope}`.`{collection}` AS d \
             WHERE MATCH(`{index}`, '{query}') \
             ORDER BY RANK(`{index}`) DESC \
             LIMIT {limit} OFFSET {offset}",
            index = index_name,
            scope = scope_name,
            collection = collection_name,
            query = safe_query,
            limit = limit,
            offset = offset
        );

        let query_obj =
            couchbase_lite::Query::new(&database, couchbase_lite::QueryLanguage::N1QL, &n1ql)
                .map_err(|e| {
                    LabeledError::new("Failed to create FTS query")
                        .with_label(format!("Query error: {}", e), span)
                })?;

        let mut result_set = query_obj.execute().map_err(|e| {
            LabeledError::new("FTS query execution failed")
                .with_label(format!("Database error: {}", e), span)
        })?;

        let mut results = Vec::new();
        while let Some(result) = result_set.next_row() {
            results.push(crate::fleece_nu::fleece_to_nu(
                result.as_dict().as_value(),
                span,
            ));
        }

        if results.is_empty() {
            Ok(PipelineData::Value(Value::list(vec![], span), None))
        } else {
            Ok(PipelineData::Value(Value::list(results, span), None))
        }
    }
}
