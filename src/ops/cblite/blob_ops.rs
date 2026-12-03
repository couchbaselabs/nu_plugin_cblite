//! Blob management operations for CouchbaseLite plugin
//!
//! This module handles blob-related operations including creating, reading,
//! and managing binary data in Couchbase Lite databases.

use crate::context::CblContext;
use crate::ops::document_ops::{DocumentOperations, open_database};
use crate::ops::operations::{DatabaseConnection, SuccessFormatter};
use couchbase_lite::{Blob, ConcurrencyControl, FleeceReference};
use nu_protocol::{LabeledError, PipelineData, Span};
use std::path::PathBuf;

/// Blob management operations
pub struct BlobOperations;
impl DatabaseConnection for BlobOperations {}

impl BlobOperations {
    /// Get blob information with optional database parameters
    pub fn get_blob_info_with_params(
        context: &CblContext,
        document_id: String,
        property: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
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
        let document = collection.get_document(&document_id).map_err(|e| {
            LabeledError::new("Failed to get document")
                .with_label(format!("Database error: {}", e), span)
        })?;

        let props = document.properties();
        let blob = props.get(property.as_str()).as_blob().ok_or_else(|| {
            LabeledError::new("Not a blob").with_label(
                format!(
                    "Property '{}' of document '{}' is not a blob",
                    property, document_id
                ),
                span,
            )
        })?;

        Ok(SuccessFormatter::simple(
            &format!(
                "Blob info for document '{}' property '{}'\n '{}'",
                document_id,
                property,
                blob.properties()
            ),
            span,
        ))
    }

    /// Create a blob from file content with optional database parameters
    pub fn create_blob_from_file_with_params(
        context: &CblContext,
        document_id: String,
        property: String,
        file_path: PathBuf,
        content_type: Option<String>,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Read file content
        let content = std::fs::read(&file_path).map_err(|e| {
            LabeledError::new("Failed to read file")
                .with_label(format!("File read error: {}", e), span)
        })?;

        // Determine content type if not provided
        let content_type = content_type.unwrap_or_else(|| Self::guess_content_type(&file_path));

        let mut database = Self.open_database(context, db_name, db_path, encryption_key, span)?;

        // The content is stored now; the document only references it.
        let blob = database
            .create_blob(&content, content_type.as_str())
            .map_err(|e| {
                LabeledError::new("Failed to store blob").with_label(format!("{e}"), span)
            })?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) =
            if let (None, None) = (scope.as_ref(), collection.as_ref()) {
                // No parameters provided, use context defaults
                DocumentOperations::get_scope_collection(context)?.clone()
            } else {
                // Parameters provided, use them with fallbacks to context
                let (mut scope_name, mut collection_name) =
                    DocumentOperations::get_scope_collection(context)?.clone();

                // Override with provided parameters if given
                if let Some(param_scope) = scope {
                    scope_name = param_scope;
                }
                if let Some(param_collection) = collection {
                    collection_name = param_collection;
                }

                (scope_name, collection_name)
            };

        database
            .in_transaction(|db| {
                let scope_result = db.scope(scope_name.clone())?;
                let scope = scope_result.ok_or_else(|| couchbase_lite::Error::default())?;

                let collection_result = scope.collection(collection_name.clone())?;
                let mut collection =
                    collection_result.ok_or_else(|| couchbase_lite::Error::default())?;

                let mut doc = collection.get_document(document_id.as_str())?;
                doc.mutable_properties()
                    .at(property.as_str())
                    .put_blob(&blob);
                collection.save_document_with_concurency_control(
                    &mut doc,
                    ConcurrencyControl::LastWriteWins,
                )
            })
            .map_err(|e| {
                LabeledError::new("Failed to attach blob")
                    .with_label(format!("Document '{}': {}", document_id, e), span)
            })?;

        let record: Vec<(String, nu_protocol::Value)> = vec![
            (
                "digest".to_string(),
                nu_protocol::Value::string(blob.digest(), span),
            ),
            (
                "content_type".to_string(),
                nu_protocol::Value::string(content_type, span),
            ),
            (
                "size".to_string(),
                nu_protocol::Value::int(content.len() as i64, span),
            ),
            (
                "file_path".to_string(),
                nu_protocol::Value::string(file_path.to_string_lossy().to_string(), span),
            ),
        ];

        Ok(nu_protocol::PipelineData::Value(
            nu_protocol::Value::record(nu_protocol::Record::from_iter(record), span),
            None,
        ))
    }

    /// Guess content type from file extension
    fn guess_content_type(file_path: &PathBuf) -> String {
        let extension = file_path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("bin");

        match extension.to_lowercase().as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "pdf" => "application/pdf",
            "txt" => "text/plain",
            "json" => "application/json",
            "xml" => "application/xml",
            "zip" => "application/zip",
            _ => "application/octet-stream",
        }
        .to_string()
    }

    /// Delete a blob from a document with optional database parameters
    pub fn delete_blob_with_params(
        context: &CblContext,
        document_id: String,
        property: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut database = Self.open_database(context, db_name, db_path, encryption_key, span)?;

        // Get scope and collection from parameters first, then context, then default
        let (scope_name, collection_name) =
            if let (None, None) = (scope.as_ref(), collection.as_ref()) {
                // No parameters provided, use context defaults
                DocumentOperations::get_scope_collection(context)?.clone()
            } else {
                // Parameters provided, use them with fallbacks to context
                let (mut scope_name, mut collection_name) =
                    DocumentOperations::get_scope_collection(context)?.clone();

                // Override with provided parameters if given
                if let Some(param_scope) = scope {
                    scope_name = param_scope;
                }
                if let Some(param_collection) = collection {
                    collection_name = param_collection;
                }

                (scope_name, collection_name)
            };

        database
            .in_transaction(|db| {
                let scope_result = db.scope(scope_name.clone())?;
                let scope = scope_result.ok_or_else(|| couchbase_lite::Error::default())?;

                let collection_result = scope.collection(collection_name.clone())?;
                let mut collection =
                    collection_result.ok_or_else(|| couchbase_lite::Error::default())?;

                let mut doc = collection.get_document(document_id.as_str())?;
                doc.mutable_properties().remove(property.as_str());
                collection.save_document_with_concurency_control(
                    &mut doc,
                    ConcurrencyControl::LastWriteWins,
                )
            })
            .map_err(|e| {
                LabeledError::new("Failed to remove blob")
                    .with_label(format!("Document '{}': {}", document_id, e), span)
            })?;

        Ok(SuccessFormatter::simple(
            &format!(
                "Blob removed successfully from '{}' property '{}'",
                document_id, property
            ),
            span,
        ))
    }

    // ── standalone blob ops ───────────────────────────────────────────────────

    /// Save a blob to the database without associating it with any document.
    /// Returns the blob's SHA-1 digest string (e.g. `"sha1-abc123..."`).
    pub fn save_standalone_blob_with_params(
        context: &CblContext,
        file_path: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = Self.open_database(context, db_name, db_path, encryption_key, span)?;

        let path = PathBuf::from(&file_path);
        let content_type = Self::guess_content_type(&path);
        let data = std::fs::read(&path).map_err(|e| {
            LabeledError::new("Failed to read file").with_label(format!("{e}"), span)
        })?;

        let blob = database.create_blob(&data, &content_type).map_err(|e| {
            LabeledError::new("Failed to save blob").with_label(format!("{e}"), span)
        })?;

        Ok(SuccessFormatter::simple(blob.digest(), span))
    }

    /// Retrieve a standalone blob from the database by its SHA-1 digest string.
    /// Returns the blob's metadata properties, or an error if not found.
    pub fn get_standalone_blob_with_params(
        context: &CblContext,
        digest: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = Self.open_database(context, db_name, db_path, encryption_key, span)?;

        match Blob::get_from_database(&database, &digest)
            .map_err(|e| LabeledError::new("Failed to get blob").with_label(format!("{e}"), span))?
        {
            Some(blob) => Ok(SuccessFormatter::simple(
                &format!("{}", blob.properties()),
                span,
            )),
            None => Err(LabeledError::new("Blob not found")
                .with_label(format!("No blob with digest '{digest}'"), span)),
        }
    }

    /// Delete a standalone blob from the database by compacting and verifying removal.
    /// Returns an error if the blob is still referenced by a document after compaction.
    pub fn delete_standalone_blob_with_params(
        context: &CblContext,
        digest: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let mut database = Self.open_database(context, db_name, db_path, encryption_key, span)?;

        Blob::delete_from_database(&mut database, &digest).map_err(|e| {
            LabeledError::new("Failed to delete blob").with_label(
                format!("Blob '{digest}' still referenced by a document or compact failed: {e}"),
                span,
            )
        })?;

        Ok(SuccessFormatter::simple(
            &format!("Blob '{digest}' deleted"),
            span,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::CblContext;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_guess_content_type() {
        let jpg_path = PathBuf::from("test.jpg");
        let txt_path = PathBuf::from("test.txt");
        let unknown_path = PathBuf::from("test.unknown");

        assert_eq!(BlobOperations::guess_content_type(&jpg_path), "image/jpeg");
        assert_eq!(BlobOperations::guess_content_type(&txt_path), "text/plain");
        assert_eq!(
            BlobOperations::guess_content_type(&unknown_path),
            "application/octet-stream"
        );
    }
}
