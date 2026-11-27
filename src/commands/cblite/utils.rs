use std::path::Path;
use crate::context::CblContext;
use nu_protocol::ast::PathMember;
use nu_protocol::{LabeledError, ShellError, Span, Value};

// TODO: Replace the json/value converter code with from json dependency when starting using nu 101 or above

pub fn substitute_context_placeholders(query: &str, context: &CblContext) -> String {
    let mut result = query.to_string();

    // Get current scope and collection from the active database's info
    let (current_scope, current_collection) = {
        if let Some(active_db_name) = &*context.active.lock().unwrap() {
            if let Some(db_info) = context.registered_databases.get(active_db_name) {
                let scope = db_info.active_scope.lock().unwrap().clone();
                let collection = db_info.active_collection.lock().unwrap().clone();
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

pub fn value_to_json_value(
    engine: &nu_plugin::EngineInterface,
    v: &Value,
    call_span: Span,
    serialize_types: bool,
) -> Result<nu_json::Value, ShellError> {
    let span = v.span();
    Ok(match v {
        Value::Bool { val, .. } => nu_json::Value::Bool(*val),
        Value::Filesize { val, .. } => nu_json::Value::I64(val.get()),
        Value::Duration { val, .. } => nu_json::Value::I64(*val),
        Value::Date { val, .. } => nu_json::Value::String(val.to_string()),
        Value::Float { val, .. } => nu_json::Value::F64(*val),
        Value::Int { val, .. } => nu_json::Value::I64(*val),
        Value::Nothing { .. } => nu_json::Value::Null,
        Value::String { val, .. } => nu_json::Value::String(val.to_string()),
        Value::Glob { val, .. } => nu_json::Value::String(val.to_string()),
        Value::CellPath { val, .. } => nu_json::Value::Array(
            val.members
                .iter()
                .map(|x| match &x {
                    PathMember::String { val, .. } => Ok(nu_json::Value::String(val.clone())),
                    PathMember::Int { val, .. } => Ok(nu_json::Value::U64(*val as u64)),
                })
                .collect::<Result<Vec<nu_json::Value>, ShellError>>()?,
        ),

        Value::List { vals, .. } => {
            nu_json::Value::Array(json_list(engine, vals, call_span, serialize_types)?)
        }
        Value::Error { error, .. } => return Err(*error.clone()),
        Value::Closure {  .. } => {
            return Err(ShellError::UnsupportedInput {
                msg: "closures are currently not deserializable (use --serialize to serialize as a string)".into(),
                input: "value originates from here".into(),
                msg_span: call_span,
                input_span: span,
            });
        }
        Value::Range { .. } => nu_json::Value::Null,
        Value::Binary { val, .. } => {
            nu_json::Value::Array(val.iter().map(|x| nu_json::Value::U64(*x as u64)).collect())
        }
        Value::Record { val, .. } => {
            let mut m = nu_json::Map::new();
            for (k, v) in &**val {
                m.insert(
                    k.clone(),
                    value_to_json_value(engine, v, call_span, serialize_types)?,
                );
            }
            nu_json::Value::Object(m)
        }
        Value::Custom { val, .. } => {
            let collected = val.to_base_value(span)?;
            value_to_json_value(engine, &collected, call_span, serialize_types)?
        }
    })
}

fn json_list(
    engine: &nu_plugin::EngineInterface,
    input: &[Value],
    call_span: Span,
    serialize_types: bool,
) -> Result<Vec<nu_json::Value>, ShellError> {
    let mut out = vec![];

    for value in input {
        out.push(value_to_json_value(
            engine,
            value,
            call_span,
            serialize_types,
        )?);
    }

    Ok(out)
}

fn convert_nujson_to_value(value: nu_json::Value, span: Span) -> Value {

    match value {
        nu_json::Value::Array(array) => Value::list(
            array
                .into_iter()
                .map(|x| convert_nujson_to_value(x, span))
                .collect(),
            span,
        ),
        nu_json::Value::Bool(b) => Value::bool(b, span),
        nu_json::Value::F64(f) => Value::float(f, span),
        nu_json::Value::I64(i) => Value::int(i, span),
        nu_json::Value::Null => Value::nothing(span),
        nu_json::Value::Object(k) => Value::record(
            k.into_iter()
                .map(|(k, v)| (k, convert_nujson_to_value(v, span)))
                .collect(),
            span,
        ),
        nu_json::Value::U64(u) => {
            if u > i64::MAX as u64 {
                Value::error(
                    ShellError::CantConvert {
                        to_type: "i64 sized integer".into(),
                        from_type: "value larger than i64".into(),
                        span,
                        help: None,
                    },
                    span,
                )
            } else {
                Value::int(u as i64, span)
            }
        }
        nu_json::Value::String(s) => Value::string(s, span),
    }
}

pub(crate) fn convert_string_to_value(string_input: &str, span: Span) -> Result<Value, ShellError> {
    match nu_json::from_str(string_input) {
        Ok(value) => Ok(convert_nujson_to_value(value, span)),

        Err(x) => match x {
            nu_json::Error::Syntax(_, row, col) => {
                let label = x.to_string();
                let label_span = from_row_column(row, col, string_input);
                Err(json_parsing_error(string_input, span, label, label_span))
            }
            x => Err(ShellError::CantConvert {
                to_type: format!("structured json data ({x})"),
                from_type: "string".into(),
                span,
                help: None,
            }),
        },
    }
}

fn convert_string_to_value_strict(string_input: &str, span: Span) -> Result<Value, ShellError> {
    match serde_json::from_str(string_input) {
        Ok(value) => Ok(convert_nujson_to_value(value, span)),
        Err(err) => Err(if err.is_syntax() {
            let label = err.to_string();
            let label_span = from_row_column(err.line(), err.column(), string_input);
            json_parsing_error(string_input, span, label, label_span)
        } else {
            ShellError::CantConvert {
                to_type: format!("structured json data ({err})"),
                from_type: "string".into(),
                span,
                help: None,
            }
        }),
    }
}

fn json_parsing_error(string_input: &str, span: Span, label: String, label_span: Span) -> ShellError {
    ShellError::Generic(
        nu_protocol::shell_error::generic::GenericError::new(
            "Error while parsing JSON text",
            "error parsing JSON text",
            span,
        )
        .with_inner([ShellError::OutsideSpannedLabeledError {
            src: string_input.into(),
            error: "Error while parsing JSON text".into(),
            msg: label,
            span: label_span,
        }]),
    )
}

/// Converts row and column in a String to a Span, assuming bytes (1-based rows)
pub fn from_row_column(row: usize, col: usize, contents: &str) -> Span {
    let mut cur_row = 1;
    let mut cur_col = 1;

    for (offset, curr_byte) in contents.bytes().enumerate() {
        if curr_byte == b'\n' {
            cur_row += 1;
            cur_col = 1;
        } else if cur_row >= row && cur_col >= col {
            return Span::new(offset, offset);
        } else {
            cur_col += 1;
        }
    }

    Span {
        start: contents.len(),
        end: contents.len(),
    }
}

/// Parse a vector string into a Vec<f64>
/// Supports formats like "[0.1, 0.2, 0.3]" or "0.1, 0.2, 0.3"
pub fn parse_vector_string(vector_str: &str) -> Result<Vec<f64>, ShellError> {
    let trimmed = vector_str.trim();

    // Remove brackets if present
    let cleaned = if trimmed.starts_with('[') && trimmed.ends_with(']') {
        trimmed[1..trimmed.len()-1].trim()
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