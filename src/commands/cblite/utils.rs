use crate::context::CblContext;
use crate::sync_ext::LockExt;
use nu_protocol::{LabeledError, ShellError, Span};
use std::path::Path;

pub fn substitute_context_placeholders(query: &str, context: &CblContext) -> String {
    let mut result = query.to_string();

    // Get current scope and collection from the active database's info
    let (current_scope, current_collection) = {
        if let Some(active_db_name) = &*context.active.lock_or_recover() {
            if let Some(db_info) = context.registered_databases.get(active_db_name) {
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

    // Replace common placeholders with current context
    if let (Some(scope), Some(collection)) = (current_scope, current_collection) {
        let full_path = format!("{}.{}", scope, collection);

        // Replace common patterns
        result = result.replace("${collection}", &full_path);
        result = result.replace("$collection", &full_path);
        result = result.replace("{collection}", &full_path);

        // Replace individual components
        result = result.replace("${scope}", &scope);
        result = result.replace("${col}", &collection);
    }

    result
}

/// Parse a vector string into a Vec<f64>
/// Supports formats like "[0.1, 0.2, 0.3]" or "0.1, 0.2, 0.3"
pub fn parse_vector_string(vector_str: &str) -> Result<Vec<f64>, ShellError> {
    let trimmed = vector_str.trim();

    // Remove brackets if present
    let cleaned = if trimmed.starts_with('[') && trimmed.ends_with(']') {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    };

    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    // Split by comma and parse each element
    let mut result = Vec::new();
    for part in cleaned.split(',') {
        let part = part.trim();
        if !part.is_empty() {
            match part.parse::<f64>() {
                Ok(value) => result.push(value),
                Err(_) => {
                    return Err(ShellError::CantConvert {
                        to_type: "vector of numbers".into(),
                        from_type: "string".into(),
                        span: Span::unknown(),
                        help: Some(format!("Failed to parse '{}' as a number", part)),
                    });
                }
            }
        }
    }

    Ok(result)
}

pub fn rename_file_path(
    directory: Option<&str>,
    current_dir: &str,
) -> Result<std::path::PathBuf, LabeledError> {
    let dir = directory.unwrap_or(".");
    Ok(Path::new(current_dir).join(dir))
}
