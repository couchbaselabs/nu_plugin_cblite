//! Document operations for CouchbaseLite plugin
//!
//! This module handles all document-related operations including CRUD operations
//! (Create, Read, Update, Delete) and document listing.

use couchbase_lite::{
    Database, DatabaseConfiguration, Document, EncryptionAlgorithm, EncryptionKey, FleeceReference,
};
use nu_plugin::EngineInterface;
use nu_protocol::{LabeledError, PipelineData, Span, Value};
use std::path::Path;

use crate::context::CblContext;
use crate::ops::operations::{DatabaseConnection, SuccessFormatter};

/// Open a database using the standard pattern used throughout the application
///
/// This function implements the default database opening logic that handles:
/// 1. Opening a database with explicit name and path parameters
/// 2. Opening a database with just a name (from registered databases)
/// 3. Using the active database from context
///
/// Returns a Database instance or an error if no valid database can be opened.
pub fn open_database(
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
        } else {
            None
        };

        let db_path_obj = Path::new(&path);
        let config = DatabaseConfiguration {
            directory: db_path_obj,
            #[cfg(feature = "enterprise")]
            encryption_key,
            #[cfg(not(feature = "enterprise"))]
            encryption_key: None,
        };
        Database::open(&name, Some(config)).map_err(|e| {
            LabeledError::new("Failed to open specified database")
                .with_label(format!("Database error: {}", e), span)
        })?
    } else if let Some(name) = db_name {
        // Open database with name from registered databases
        let db_info = context
            .get_registered_databases()
            .get(name.as_str())
            .ok_or_else(|| {
                LabeledError::new("Database not found in registered databases").with_label(
                    format!(
                        "Database '{}' is not registered. Use 'cbl-cbm register' to register it.",
                        name
                    ),
                    span,
                )
            })?;
        let path = db_info.path.clone();
        let registered_encryption_key = db_info.encryption_key.clone();

        #[cfg(feature = "enterprise")]
        let encryption_key = if let Some(key) = registered_encryption_key {
            EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
        } else {
            None
        };

        let db_path_obj = Path::new(&path);
        let config = DatabaseConfiguration {
            directory: db_path_obj,
            #[cfg(feature = "enterprise")]
            encryption_key,
            #[cfg(not(feature = "enterprise"))]
            encryption_key: None,
        };
        Database::open(&name, Some(config)).map_err(|e| {
            LabeledError::new("Failed to open specified database")
                .with_label(format!("Database error: {}", e), span)
        })?
    } else {
        // Use context database
        context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database in context").with_label(
                "Provide database parameters or use 'cbl-cbm use <database>' to select a database",
                span,
            )
        })?
    };

    Ok(database)
}

/// Convert CouchbaseLite errors to Nushell LabeledError
pub fn cbl_error_to_labeled_error(
    error: couchbase_lite::Error,
    context: &str,
    span: Span,
) -> LabeledError {
    LabeledError::new(format!("CouchbaseLite error in {}", context))
        .with_label(format!("Database error: {}", error), span)
}

/// Document management operations
pub struct DocumentOperations;

impl DatabaseConnection for DocumentOperations {}
impl DocumentOperations {
    /// Convert a Nushell record to document properties, encrypting the given top-level fields.
    ///
    /// Values keep their types: nested records and lists become Fleece dicts and arrays.
    fn build_document_properties(
        data: &Value,
        encrypt_fields: &[String],
        span: Span,
    ) -> Result<couchbase_lite::MutableDict, LabeledError> {
        let Value::Record { val: record, .. } = data else {
            return Err(LabeledError::new("Document data must be an object")
                .with_label(format!("Expected a record, got {}", data.get_type()), span));
        };

        let mut props = couchbase_lite::MutableDict::new();
        for (key, value) in record.iter() {
            if encrypt_fields.contains(key) {
                props
                    .at(key)
                    .put_string(Self::encrypt_field_value(value, span)?);
            } else {
                crate::fleece_nu::nu_to_fleece(value, props.at(key), span).map_err(|e| {
                    LabeledError::new("Failed to convert data")
                        .with_label(format!("Field '{key}': {e}"), span)
                })?;
            }
        }
        Ok(props)
    }

    /// Encrypt a field value using a simple encryption scheme
    fn encrypt_field_value(value: &Value, span: Span) -> Result<String, LabeledError> {
        // For now, implement a simple base64 encoding as "encryption"
        // In a real implementation, you would use proper encryption algorithms
        let mut scratch = couchbase_lite::MutableDict::new();
        crate::fleece_nu::nu_to_fleece(value, scratch.at("value"), span).map_err(|e| {
            LabeledError::new("Failed to convert data").with_label(format!("{e}"), span)
        })?;
        let value_str = scratch.get("value").to_json();
        let encoded = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            value_str.as_bytes(),
        );
        Ok(format!("encrypted:{}", encoded))
    }

    fn decrypt_document_fields(
        value: Value,
        decrypt_fields: &[String],
    ) -> Result<Value, LabeledError> {
        // For now, implement a simple base64 encoding as "encryption"
        // In a real implementation, you would use proper encryption algorithms
        match value {
            Value::Record {
                val, internal_span, ..
            } => {
                let mut out = nu_protocol::Record::with_capacity(val.len());
                for (key, item) in val.into_owned() {
                    let item = if decrypt_fields.contains(&key) {
                        match &item {
                            Value::String {
                                val: s,
                                internal_span,
                                ..
                            } => {
                                match s.strip_prefix("encrypted:") {
                                    Some(stripped) => {
                                        let decoded = base64::Engine::decode(
                                            &base64::engine::general_purpose::STANDARD,
                                            stripped.as_bytes(),
                                        )
                                        .map_err(|_| {
                                            LabeledError::new("Failed to decrypt document")
                                        })?;
                                        let decoded_string = String::from_utf8(decoded)
                                        .map_err(|_| LabeledError::new("Failed to convert decrypted data to UTF-8 string"))?;
                                        Value::string(decoded_string, *internal_span)
                                    }
                                    None => item,
                                }
                            }
                            _ => item,
                        }
                    } else {
                        // Recursively process nested records and lists
                        Self::decrypt_document_fields(item, decrypt_fields)?
                    };
                    out.push(key, item);
                }
                Ok(Value::record(out, internal_span))
            }
            Value::List {
                vals,
                internal_span,
                ..
            } => {
                let items = vals
                    .into_iter()
                    .map(|item| Self::decrypt_document_fields(item, decrypt_fields))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::list(items, internal_span))
            }
            other => Ok(other),
        }
    }
    /// Build appropriate query string based on current context
    fn build_documents_query(context: &CblContext) -> String {
        if let Some(active_db_name) = &context.get_active() {
            if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                if let (Some(_scope), Some(_collection)) = (
                    &*db_info.active_scope.lock().unwrap(),
                    &*db_info.active_collection.lock().unwrap(),
                ) {
                    // For now, use simple query - collections may not be fully supported
                    return "SELECT _id, * FROM _default".to_string();
                }
            }
        }
        "SELECT _id, * FROM _default".to_string()
    }

    /// Execute documents query and return results
    fn execute_documents_query(
        database: couchbase_lite::Database,
        query_str: &str,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let query =
            couchbase_lite::Query::new(&database, couchbase_lite::QueryLanguage::N1QL, query_str)
                .map_err(|e| {
                LabeledError::new("Query creation failed")
                    .with_label(format!("Query error: {}", e), span)
            })?;

        let mut result_set = query.execute().map_err(|e| {
            LabeledError::new("Query execution failed")
                .with_label(format!("Execution error: {}", e), span)
        })?;

        // Process results
        let mut records = Vec::new();

        while let Some(result) = result_set.next_row() {
            records.push(crate::fleece_nu::fleece_to_nu(
                result.as_dict().as_value(),
                span,
            ));
        }

        Ok(PipelineData::Value(Value::list(records, span), None))
    }

    /// Check if a document exists by ID with optional database parameters
    pub fn document_exists_with_params(
        context: &CblContext,
        doc_id: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db_name,
                db_path,
                _encryption_key,
                scope,
                collection,
                span,
            )?;

        let scope_result = database.scope(scope_name).map_err(|e| {
            LabeledError::new("Failed to get scope").with_label(format!("Scope error: {}", e), span)
        })?;
        let scope = scope_result.ok_or_else(|| {
            LabeledError::new("Scope not found")
                .with_label("The specified scope does not exist", span)
        })?;

        let collection_result = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The specified collection does not exist", span)
        })?;

        // Try to get the document - if it succeeds, it exists
        match collection.get_document(&doc_id) {
            Ok(_) => Ok(SuccessFormatter::simple("true", span)),
            Err(_) => Ok(SuccessFormatter::simple("false", span)),
        }
    }

    /// Insert a new document with optional database parameters (fails if document already exists)
    pub fn insert_document_with_params(
        &self,
        context: &CblContext,
        _engine: &EngineInterface,
        doc_id: String,
        data: Value,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        encrypt_fields: Vec<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) =
                Self::get_scope_collection(context)?.clone();

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };

        // Check if document already exists
        let scope_result = database.scope(scope_name.clone()).map_err(|e| {
            LabeledError::new("Failed to get scope").with_label(format!("Scope error: {}", e), span)
        })?;
        let scope = scope_result.ok_or_else(|| {
            LabeledError::new("Scope not found")
                .with_label("The specified scope does not exist", span)
        })?;
        let collection_result = scope.collection(collection_name.clone()).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The specified collection does not exist", span)
        })?;

        if collection.get_document(&doc_id).is_ok() {
            return Err(LabeledError::new("Document already exists").with_label(
                format!(
                    "Document '{}' already exists in collection '{}'",
                    doc_id, collection_name
                ),
                span,
            ));
        }

        // Convert the Nushell value to document properties (conversion errors are reported as such)
        let props = Self::build_document_properties(&data, &encrypt_fields, span)?;

        // Use transaction to create the document
        let scope_name_clone = scope_name.clone();
        let collection_name_clone = collection_name.clone();
        let result = database.in_transaction(|db| {
            // Create document with specific ID
            let mut doc = Document::new_with_id(&doc_id);

            // Set document properties
            doc.set_properties(&props);

            let scope_result = db.scope(scope_name_clone.clone())?;
            let scope = scope_result.ok_or_else(|| couchbase_lite::Error::default())?;

            let collection_result = scope.collection(collection_name_clone.clone())?;
            let mut collection =
                collection_result.ok_or_else(|| couchbase_lite::Error::default())?;

            collection.save_document_with_concurency_control(
                &mut doc,
                couchbase_lite::ConcurrencyControl::LastWriteWins,
            )?;

            Ok(format!("Document '{}' inserted successfully", doc_id))
        });

        match result {
            Ok(message) => Ok(SuccessFormatter::simple(&message, span)),
            Err(e) => Err(LabeledError::new("Failed to insert document")
                .with_label(format!("Database error: {}", e), span)),
        }
    }

    /// Get a document by ID with optional database parameters
    pub fn get_document_with_params(
        context: &CblContext,
        doc_id: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        decrypt_fields: Vec<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let (database, scope_name, collection_name) = Self
            .get_database_scope_collection_names_with_params(
                context,
                db_name,
                db_path,
                encryption_key,
                scope,
                collection,
                span,
            )?;

        let scope_result = database.scope(scope_name).map_err(|e| {
            LabeledError::new("Failed to get scope").with_label(format!("Scope error: {}", e), span)
        })?;
        let scope = scope_result.ok_or_else(|| {
            LabeledError::new("Scope not found")
                .with_label("The specified scope does not exist", span)
        })?;

        let collection_result = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The specified collection does not exist", span)
        })?;

        // Get the document from the collection
        let document = collection.get_document(&doc_id).map_err(|e| {
            LabeledError::new("Failed to get document")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Convert document to Nushell Value
        let mut nushell_value =
            crate::fleece_nu::fleece_to_nu(document.properties().as_value(), span);

        // Decrypt specified fields if needed
        if !decrypt_fields.is_empty() {
            nushell_value = Self::decrypt_document_fields(nushell_value, &decrypt_fields)?;
        }

        Ok(PipelineData::Value(nushell_value, None))
    }

    /// Create or update a document with optional database parameters
    pub fn upsert_document_with_params(
        &self,
        context: &CblContext,
        _engine: &EngineInterface,
        doc_id: String,
        data: Value,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        encrypt_fields: Vec<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Convert the Nushell value to document properties (conversion errors are reported as such)
        let props = Self::build_document_properties(&data, &encrypt_fields, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) =
                DocumentOperations::get_scope_collection(context)?;

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };

        // Use transaction to create/update the document
        let scope_name_clone = scope_name.clone();
        let collection_name_clone = collection_name.clone();
        let result = database.in_transaction(|db| {
            // Create document with specific ID
            let mut doc = Document::new_with_id(&doc_id);

            // Set document properties
            doc.set_properties(&props);

            let scope_result = db.scope(scope_name_clone.clone())?;
            let scope = scope_result.ok_or_else(|| couchbase_lite::Error::default())?;

            let collection_result = scope.collection(collection_name_clone.clone())?;
            let mut collection =
                collection_result.ok_or_else(|| couchbase_lite::Error::default())?;

            collection.save_document_with_concurency_control(
                &mut doc,
                couchbase_lite::ConcurrencyControl::LastWriteWins,
            )?;

            Ok(format!("Document '{}' saved successfully", doc_id))
        });

        match result {
            Ok(message) => Ok(SuccessFormatter::simple(&message, span)),
            Err(e) => Err(LabeledError::new("Failed to upsert document")
                .with_label(format!("Database error: {}", e), span)),
        }
    }

    /// Remove a document by ID with optional database parameters
    pub fn remove_document_with_params(
        &self,
        context: &CblContext,
        doc_id: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) =
                Self::get_scope_collection(context)?.clone();

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };

        // Use transaction to delete the document
        let scope_name_clone = scope_name.clone();
        let collection_name_clone = collection_name.clone();
        let result = database.in_transaction(|db| {
            let scope_result = db.scope(scope_name_clone.clone())?;
            let scope = scope_result.ok_or_else(|| couchbase_lite::Error::default())?;

            let collection_result = scope.collection(collection_name_clone.clone())?;
            let mut collection =
                collection_result.ok_or_else(|| couchbase_lite::Error::default())?;

            // Get the document first to check if it exists
            let mut document = collection.get_document(&doc_id)?;

            // Delete the document using the collection
            collection.delete_document(&mut document)?;

            Ok(format!("Document '{}' removed successfully", doc_id))
        });

        match result {
            Ok(message) => Ok(SuccessFormatter::simple(&message, span)),
            Err(e) => Err(LabeledError::new("Failed to remove document")
                .with_label(format!("Database error: {}", e), span)),
        }
    }

    /// List documents with optional database parameters and limit/offset
    pub fn list_documents_with_params(
        &self,
        context: &CblContext,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        limit: Option<usize>,
        offset: Option<usize>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Build query string based on provided parameters or context
        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) =
                Self::get_scope_collection(context)?.clone();

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };

        let query_str = format!("SELECT _id, * FROM {}.{}", scope_name, collection_name);

        // Add LIMIT and OFFSET if specified
        let mut final_query = query_str;
        if let Some(l) = limit {
            final_query.push_str(&format!(" LIMIT {}", l));
        }
        if let Some(o) = offset {
            final_query.push_str(&format!(" OFFSET {}", o));
        }

        // Execute query and process results
        Self::execute_documents_query(database, &final_query, span)
    }

    pub fn import_documents(
        &self,
        context: &CblContext,
        _engine: &EngineInterface,
        input: PipelineData,
        id_column: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Collect all input data into a list of values
        let values: Vec<Value> = input.into_iter().collect();

        if values.is_empty() {
            return Ok(PipelineData::Value(Value::list(vec![], span), None));
        }

        // Process each record and extract documents
        let mut documents = Vec::new();
        let results = Vec::new();

        for (index, value) in values.iter().enumerate() {
            match value {
                Value::Record { val, .. } => {
                    // Extract document ID from the specified column
                    let mut doc_id = None;

                    for (k, v) in val.iter() {
                        if k == &id_column {
                            // Convert the ID value to string
                            doc_id = match v {
                                Value::String { val, .. } => Some(val.clone()),
                                Value::Int { val, .. } => Some(val.to_string()),
                                _ => Some(v.coerce_string().map_err(|e| {
                                    LabeledError::new("Failed to convert ID to string").with_label(
                                        format!("ID conversion error at record {}: {}", index, e),
                                        span,
                                    )
                                })?),
                            };
                        }
                    }

                    let doc_id = doc_id.ok_or_else(|| {
                        LabeledError::new("Missing document ID").with_label(
                            format!(
                                "No '{}' column found in record at index {}",
                                id_column, index
                            ),
                            span,
                        )
                    })?;

                    // Convert the whole record to document properties up front, so a value that
                    // can't be stored is reported with its record, not as a database error
                    let content = crate::fleece_nu::record_to_dict(val, span).map_err(|e| {
                        LabeledError::new("Failed to convert value").with_label(
                            format!("Conversion error at record {}: {}", index, e),
                            span,
                        )
                    })?;

                    documents.push((doc_id, content));
                }
                _ => {
                    return Err(LabeledError::new("Invalid input data").with_label(
                        format!(
                            "Expected record at index {}, got {:?}",
                            index,
                            value.get_type()
                        ),
                        span,
                    ));
                }
            }
        }

        // Get database connection
        let mut database = self.open_database(context, db_name, db_path, _encryption_key, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) = {
            // Start with context values
            let (mut scope_name, mut collection_name) =
                Self::get_scope_collection(context)?.clone();

            // Override with provided parameters if given
            if let Some(param_scope) = scope {
                scope_name = param_scope;
            }
            if let Some(param_collection) = collection {
                collection_name = param_collection;
            }

            (scope_name, collection_name)
        };
        let result = database.in_transaction(|db| {
            let scope_name_clone = scope_name.clone();
            let collection_name_clone = collection_name.clone();
            let scope_result = db
                .scope(scope_name_clone.clone())
                .map_err(|e| couchbase_lite::Error::from(e))?;

            let scope = match scope_result {
                Some(s) => s,
                None => {
                    return Err(couchbase_lite::Error::default());
                }
            };

            let collection_result = scope
                .collection(collection_name_clone.clone())
                .map_err(|e| couchbase_lite::Error::from(e))?;

            let mut collection = match collection_result {
                Some(c) => c,
                None => {
                    return Err(couchbase_lite::Error::default());
                }
            };

            // Import each document
            for (doc_id, content) in &documents {
                // Create document with specific ID
                let mut doc = Document::new_with_id(doc_id);

                // Set document properties
                doc.set_properties(content);

                collection
                    .save_document_with_concurency_control(
                        &mut doc,
                        couchbase_lite::ConcurrencyControl::LastWriteWins,
                    )
                    .map_err(|e| couchbase_lite::Error::from(e))?;
            }

            Ok(())
        });

        match result {
            Ok(_) => Ok(PipelineData::Value(Value::list(results, span), None)),
            Err(e) => Err(LabeledError::new("Failed to import documents")
                .with_label(format!("Database error: {}", e), span)),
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
    fn test_get_document_requires_context() {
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

        let result = DocumentOperations::get_document_with_params(
            &context,
            "test_doc".to_string(),
            None,
            None,
            None,
            None,
            None,
            vec![],
            Span::unknown(),
        );

        assert!(result.is_err());
        // Should fail because no active database is set
    }
}
