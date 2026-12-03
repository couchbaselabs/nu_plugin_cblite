//! Context management operations for CouchbaseLite plugin
//!
//! This module handles operations related to managing the current context,
//! including scope and collection settings, and displaying current context.

use nu_protocol::{LabeledError, PipelineData, Span};

use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;

/// Context management operations
pub struct ContextOperations;

impl ContextOperations {
    /// Display the current context information
    pub fn show_current_context(
        context: &CblContext,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let current_context = context.get_current_context();

        if current_context.is_empty() {
            return Ok(SuccessFormatter::simple("No active context", span));
        }

        let record: Vec<(String, nu_protocol::Value)> = current_context
            .into_iter()
            .map(|(key, value)| (key, nu_protocol::Value::string(value, span)))
            .collect();

        Ok(nu_protocol::PipelineData::Value(
            nu_protocol::Value::record(nu_protocol::Record::from_iter(record), span),
            None,
        ))
    }

    /// Set the current scope context
    pub fn set_scope_context(
        context: &mut CblContext,
        scope: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        context.set_scope(scope.clone());
        Ok(SuccessFormatter::simple(
            &format!("Current scope set to '{}'", scope),
            span,
        ))
    }

    /// Set the current collection context
    pub fn set_collection_context(
        context: &mut CblContext,
        collection: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        context.set_collection(collection.clone());
        Ok(SuccessFormatter::simple(
            &format!("Current collection set to '{}'", collection),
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
    fn test_show_current_context() {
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

        let result = ContextOperations::show_current_context(&context, Span::unknown());
        assert!(result.is_ok());
    }

    #[test]
    fn test_set_scope_context() {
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

        let result = ContextOperations::set_scope_context(
            &mut context,
            "test_scope".to_string(),
            Span::unknown(),
        );

        assert!(result.is_ok());
    }
}
