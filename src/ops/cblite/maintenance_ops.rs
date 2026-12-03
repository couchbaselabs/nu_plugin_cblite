//! Maintenance operations for CouchbaseLite plugin
//!
//! This module handles database maintenance operations including compaction,
//! reindexing, integrity checks, and optimization tasks.

use nu_protocol::{LabeledError, PipelineData, Span};

use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;

/// Maintenance operation types
#[derive(Debug, Clone, PartialEq)]
pub enum MaintenanceType {
    Compact,
    Reindex,
    IntegrityCheck,
    Optimize,
    FullOptimize,
}

impl MaintenanceType {
    /// Parse maintenance type from string
    pub fn from_string(s: &str) -> Result<Self, LabeledError> {
        match s.to_lowercase().as_str() {
            "compact" => Ok(MaintenanceType::Compact),
            "reindex" => Ok(MaintenanceType::Reindex),
            "integrity-check" => Ok(MaintenanceType::IntegrityCheck),
            "optimize" => Ok(MaintenanceType::Optimize),
            "full-optimize" => Ok(MaintenanceType::FullOptimize),
            _ => Err(LabeledError::new(format!(
                "Unknown maintenance type: '{}'. Valid types are: compact, reindex, integrity-check, optimize, full-optimize",
                s
            ))),
        }
    }

    /// Convert maintenance type to CouchbaseLite enum
    pub fn to_couchbase_type(&self) -> couchbase_lite::MaintenanceType {
        match self {
            MaintenanceType::Compact => couchbase_lite::MaintenanceType::Compact,
            MaintenanceType::Reindex => couchbase_lite::MaintenanceType::Reindex,
            MaintenanceType::IntegrityCheck => couchbase_lite::MaintenanceType::IntegrityCheck,
            MaintenanceType::Optimize => couchbase_lite::MaintenanceType::Optimize,
            MaintenanceType::FullOptimize => couchbase_lite::MaintenanceType::FullOptimize,
        }
    }

    /// Get description of maintenance operation
    pub fn description(&self) -> &'static str {
        match self {
            MaintenanceType::Compact => "Compact database by removing unused data",
            MaintenanceType::Reindex => "Rebuild all database indexes",
            MaintenanceType::IntegrityCheck => "Check database integrity and fix issues",
            MaintenanceType::Optimize => "Optimize database performance",
            MaintenanceType::FullOptimize => "Perform full database optimization",
        }
    }
}

/// Maintenance management operations
pub struct MaintenanceOperations;

impl MaintenanceOperations {
    /// Perform maintenance operation on the active database
    pub fn perform_maintenance(
        context: &CblContext,
        maintenance_type_str: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Parse and validate maintenance type
        let maintenance_type = MaintenanceType::from_string(&maintenance_type_str)?;

        // Get active database
        let mut database = context.get_active_database().ok_or_else(|| {
            LabeledError::new("No active database")
                .with_label("Use 'cbl-cbm use <name>' to select a database", span)
        })?;

        // Convert to CouchbaseLite maintenance type and perform operation
        let cbl_maintenance_type = maintenance_type.to_couchbase_type();
        database
            .perform_maintenance(cbl_maintenance_type)
            .map_err(|e| {
                LabeledError::new("Failed to perform maintenance")
                    .with_label(format!("Maintenance error: {}", e), span)
            })?;

        Ok(SuccessFormatter::with_details(
            "Maintenance",
            &format!(
                "'{}' ({})",
                maintenance_type_str,
                maintenance_type.description()
            ),
            span,
        ))
    }

    /// Get maintenance operation status.
    ///
    /// Maintenance operations run synchronously and complete before this plugin
    /// returns a result. There are no background operations to report on.
    pub fn get_maintenance_status(
        _context: &CblContext,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        Ok(SuccessFormatter::simple(
            "No active maintenance operations",
            span,
        ))
    }

    /// List available maintenance operations
    pub fn list_maintenance_types(span: Span) -> Result<PipelineData, LabeledError> {
        let maintenance_types = vec![
            MaintenanceType::Compact,
            MaintenanceType::Reindex,
            MaintenanceType::IntegrityCheck,
            MaintenanceType::Optimize,
            MaintenanceType::FullOptimize,
        ];

        let mut records = Vec::new();
        for mt in maintenance_types {
            let record: Vec<(String, nu_protocol::Value)> = vec![
                (
                    "type".to_string(),
                    nu_protocol::Value::string(format!("{:?}", mt).to_lowercase(), span),
                ),
                (
                    "description".to_string(),
                    nu_protocol::Value::string(mt.description(), span),
                ),
            ];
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

    /// Validate maintenance type string
    pub fn validate_maintenance_type(maintenance_type: &str) -> Result<(), LabeledError> {
        MaintenanceType::from_string(maintenance_type)?;
        Ok(())
    }

    /// Get recommended maintenance schedule based on database usage
    pub fn get_maintenance_schedule(
        _context: &CblContext,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // This would analyze database usage patterns and suggest maintenance schedule
        let recommendations = vec![
            "Compact: Weekly (Sundays 2 AM)",
            "Reindex: Monthly (1st of month 3 AM)",
            "Integrity Check: Quarterly (1st of quarter 4 AM)",
            "Optimize: As needed based on performance",
        ];

        let logs: Vec<nu_protocol::Value> = recommendations
            .iter()
            .map(|rec| nu_protocol::Value::string(rec.to_string(), span))
            .collect();

        Ok(PipelineData::Value(
            nu_protocol::Value::list(logs, span),
            None,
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
    fn test_maintenance_type_from_string() {
        assert_eq!(
            MaintenanceType::from_string("compact").unwrap(),
            MaintenanceType::Compact
        );
        assert_eq!(
            MaintenanceType::from_string("COMPACT").unwrap(),
            MaintenanceType::Compact
        );
        assert_eq!(
            MaintenanceType::from_string("reindex").unwrap(),
            MaintenanceType::Reindex
        );
        assert_eq!(
            MaintenanceType::from_string("integrity-check").unwrap(),
            MaintenanceType::IntegrityCheck
        );
        assert_eq!(
            MaintenanceType::from_string("optimize").unwrap(),
            MaintenanceType::Optimize
        );
        assert_eq!(
            MaintenanceType::from_string("full-optimize").unwrap(),
            MaintenanceType::FullOptimize
        );
        assert!(MaintenanceType::from_string("invalid").is_err());
    }

    #[test]
    fn test_maintenance_type_to_couchbase_type() {
        assert_eq!(
            MaintenanceType::Compact.to_couchbase_type(),
            couchbase_lite::MaintenanceType::Compact
        );
        assert_eq!(
            MaintenanceType::Reindex.to_couchbase_type(),
            couchbase_lite::MaintenanceType::Reindex
        );
        assert_eq!(
            MaintenanceType::IntegrityCheck.to_couchbase_type(),
            couchbase_lite::MaintenanceType::IntegrityCheck
        );
        assert_eq!(
            MaintenanceType::Optimize.to_couchbase_type(),
            couchbase_lite::MaintenanceType::Optimize
        );
        assert_eq!(
            MaintenanceType::FullOptimize.to_couchbase_type(),
            couchbase_lite::MaintenanceType::FullOptimize
        );
    }

    #[test]
    fn test_validate_maintenance_type() {
        assert!(MaintenanceOperations::validate_maintenance_type("compact").is_ok());
        assert!(MaintenanceOperations::validate_maintenance_type("invalid").is_err());
    }

    #[test]
    fn test_perform_maintenance_requires_database() {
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

        let result = MaintenanceOperations::perform_maintenance(
            &context,
            "compact".to_string(),
            Span::unknown(),
        );

        assert!(result.is_err());
        // Should fail because no active database is set
    }

    #[test]
    fn test_list_maintenance_types() {
        let result = MaintenanceOperations::list_maintenance_types(Span::unknown());
        assert!(result.is_ok());

        if let Ok(PipelineData::Value(value, _)) = result {
            if let nu_protocol::Value::List { vals, .. } = value {
                assert_eq!(vals.len(), 5); // Should have 5 maintenance types
            }
        }
    }
}
