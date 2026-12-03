//! Document expiration operations for CouchbaseLite plugin //! //! This module handles document expiration (TTL) functionality for automatic //! document cleanup and lifecycle management.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use couchbase_lite::Timestamp;
use nu_protocol::{LabeledError, PipelineData, Record, Span, Value};
use std::time::Duration;

use crate::context::CblContext;
use crate::ops::operations::{DatabaseConnection, SuccessFormatter};

/// Document expiration management operations
pub struct ExpirationOperations;
impl DatabaseConnection for ExpirationOperations {}

impl ExpirationOperations {
    /// Set expiration for a document with optional database parameters
    pub fn set_expiration_with_params(
        context: &CblContext,
        doc_id: String,
        expiration_seconds: u64,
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
                .with_label("The scope does not exist in this database", span)
        })?;

        let collection_result = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The collection does not exist in this scope", span)
        })?;

        // Get the document first
        let mut document = collection.get_document(&doc_id).map_err(|e| {
            LabeledError::new("Failed to get document")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Set expiration using the collection's set_document_expiration method
        collection
            .set_document_expiration(
                &doc_id,
                Some(Timestamp::now().add(Duration::from_secs(expiration_seconds))),
            )
            .map_err(|e| {
                LabeledError::new("Failed to set document expiration")
                    .with_label(format!("Database error: {}", e), span)
            })?;

        // Save the document with the new expiration
        collection
            .save_document_with_concurency_control(
                &mut document,
                couchbase_lite::ConcurrencyControl::LastWriteWins,
            )
            .map_err(|e| {
                LabeledError::new("Failed to save document with expiration")
                    .with_label(format!("Database error: {}", e), span)
            })?;

        let expiration_datetime = Utc::now() + ChronoDuration::seconds(expiration_seconds as i64);
        let message = format!(
            "Document '{}' will expire at {}",
            doc_id,
            expiration_datetime.format("%Y-%m-%d %H:%M:%S UTC")
        );

        Ok(SuccessFormatter::simple(&message, span))
    }

    /// Get expiration time for a document with optional database parameters
    pub fn get_expiration_with_params(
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
                .with_label("The scope does not exist in this database", span)
        })?;

        let collection_result = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The collection does not exist in this scope", span)
        })?;

        // Get the document
        let _document = collection.get_document(&doc_id).map_err(|e| {
            LabeledError::new("Failed to get document")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Since timestamp field is private, we'll return a simplified response
        // indicating that expiration exists but without specific timestamp details
        match collection.document_expiration(&doc_id) {
            Ok(Some(timesamp)) => {
                let result = Value::record(
                    Record::from_iter(vec![
                        ("document_id".to_string(), Value::string(doc_id, span)),
                        ("expires_at".to_string(), Value::int(timesamp.get(), span)),
                    ]),
                    span,
                );
                Ok(PipelineData::Value(result, None))
            }
            Ok(None) => {
                let result = Value::record(
                    Record::from_iter(vec![
                        ("document_id".to_string(), Value::string(doc_id, span)),
                        ("expires_at".to_string(), Value::string("never", span)),
                        ("seconds_until_expiry".to_string(), Value::nothing(span)),
                    ]),
                    span,
                );
                Ok(PipelineData::Value(result, None))
            }
            Err(e) => Err(LabeledError::new("Failed to get document expiration")
                .with_label(format!("Database error: {}", e), span)),
        }
    }

    pub fn remove_expiration_with_params(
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
                .with_label("The scope does not exist in this database", span)
        })?;

        let collection_result = scope.collection(collection_name).map_err(|e| {
            LabeledError::new("Failed to get collection")
                .with_label(format!("Collection error: {}", e), span)
        })?;
        let collection = collection_result.ok_or_else(|| {
            LabeledError::new("Collection not found")
                .with_label("The collection does not exist in this scope", span)
        })?;

        // Get the document first
        let mut document = collection.get_document(&doc_id).map_err(|e| {
            LabeledError::new("Failed to get document")
                .with_label(format!("Database error: {}", e), span)
        })?;

        // Remove expiration by setting it to None using collection method
        collection
            .set_document_expiration(&doc_id, None)
            .map_err(|e| {
                LabeledError::new("Failed to set expiration")
                    .with_label(format!("Database error: {}", e), span)
            })?;

        // Save the document
        collection
            .save_document_with_concurency_control(
                &mut document,
                couchbase_lite::ConcurrencyControl::LastWriteWins,
            )
            .map_err(|e| {
                LabeledError::new("Failed to save document")
                    .with_label(format!("Database error: {}", e), span)
            })?;

        let message = format!("Document '{}' will never expire", doc_id);
        Ok(SuccessFormatter::simple(&message, span))
    }

    /// Set expiration using a datetime string (e.g., "2024-12-31 23:59:59")
    pub fn set_expiration_datetime(
        context: &CblContext,
        doc_id: String,
        db_name: Option<String>,
        db_path: Option<String>,
        encryption_key: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        expiration_datetime_str: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Parse the datetime string
        let expiration_datetime = DateTime::parse_from_rfc3339(&expiration_datetime_str)
            .or_else(|_| DateTime::parse_from_str(&expiration_datetime_str, "%Y-%m-%d %H:%M:%S"))
            .or_else(|_| DateTime::parse_from_str(&expiration_datetime_str, "%Y-%m-%dT%H:%M:%S"))
            .map_err(|e| {
                LabeledError::new("Invalid datetime format").with_label(
                    format!(
                        "Expected RFC3339, ISO format, or 'YYYY-MM-DD HH:MM:SS'. Error: {}",
                        e
                    ),
                    span,
                )
            })?;

        let now = Utc::now();
        let expiration_datetime = expiration_datetime.with_timezone(&now.timezone());

        if expiration_datetime <= now {
            return Err(
                LabeledError::new("Expiration datetime must be in the future")
                    .with_label("The expiration time must be after the current time", span),
            );
        }
        let duration = expiration_datetime - now;
        let expiration_seconds = duration.num_seconds() as u64;

        Self::set_expiration_with_params(
            context,
            doc_id,
            expiration_seconds,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            span,
        )
    }

    /// Parse duration string into seconds
    pub fn parse_duration(duration_str: &str, span: Span) -> Result<u64, LabeledError> {
        let duration_str = duration_str.trim();

        if duration_str.is_empty() {
            return Err(LabeledError::new("Empty duration string")
                .with_label("Duration cannot be empty", span));
        }

        // Handle different time units
        let (number_part, unit_part) =
            if let Some(num_end) = duration_str.find(|c: char| !c.is_ascii_digit()) {
                duration_str.split_at(num_end)
            } else {
                return Err(LabeledError::new("Invalid duration format")
                    .with_label("Expected format like '30d', '24h', '3600s'", span));
            };

        let number: u64 = number_part.parse().map_err(|e| {
            LabeledError::new("Invalid number in duration")
                .with_label(format!("Cannot parse '{}': {}", number_part, e), span)
        })?;

        let seconds = match unit_part.to_lowercase().as_str() {
            "s" | "sec" | "second" | "seconds" => number,
            "m" | "min" | "minute" | "minutes" => number * 60,
            "h" | "hr" | "hour" | "hours" => number * 3600,
            "d" | "day" | "days" => number * 86400,
            "w" | "week" | "weeks" => number * 604800,
            _ => {
                return Err(LabeledError::new("Invalid time unit").with_label(
                    "Supported units: s, m, h, d, w (seconds, minutes, hours, days, weeks)",
                    span,
                ));
            }
        };

        Ok(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_duration() {
        let span = Span::unknown();

        assert_eq!(
            ExpirationOperations::parse_duration("30s", span).unwrap(),
            30
        );
        assert_eq!(
            ExpirationOperations::parse_duration("5m", span).unwrap(),
            300
        );
        assert_eq!(
            ExpirationOperations::parse_duration("2h", span).unwrap(),
            7200
        );
        assert_eq!(
            ExpirationOperations::parse_duration("1d", span).unwrap(),
            86400
        );
        assert_eq!(
            ExpirationOperations::parse_duration("1w", span).unwrap(),
            604800
        );
    }

    #[test]
    fn test_parse_duration_invalid() {
        let span = Span::unknown();

        assert!(ExpirationOperations::parse_duration("", span).is_err());
        assert!(ExpirationOperations::parse_duration("invalid", span).is_err());
        assert!(ExpirationOperations::parse_duration("30x", span).is_err());
    }
}
