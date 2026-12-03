//! Direct conversions between Couchbase Lite (Fleece) values and Nushell values.
//!
//! Documents, query rows and index values used to go through JSON text (Fleece → JSON string →
//! `nu_json` → Nushell on the way out; Nushell → `nu_json` → string → `serde_json` on the way in,
//! where everything that wasn't a string, number or bool was then stored as its JSON *text*).
//! These functions convert in one pass and keep every type:
//!
//! | Nushell                        | Fleece                                   |
//! |--------------------------------|------------------------------------------|
//! | `nothing`, `range`             | null                                     |
//! | `bool`                         | bool                                     |
//! | `int`, `filesize`, `duration`  | integer                                  |
//! | `float`                        | double                                   |
//! | `string`, `glob`, `date`       | string (a date is stored as its string)  |
//! | `binary`                       | data                                     |
//! | `list`, `cell-path`            | array                                    |
//! | `record`                       | dict                                     |
//!
//! Reading maps back the same way (a Fleece dict comes out with its keys sorted, as Fleece
//! stores them). Integers above `i64::MAX` can't be a Nushell `int` and come out as an error
//! value, as they did through JSON.

use couchbase_lite::{MutableArray, MutableDict, Slot, Value as CblValue, ValueType};
use nu_protocol::ast::PathMember;
use nu_protocol::{Record, ShellError, Span, Value};

/// Converts a Fleece value (a document property, a query row, an index value...) to a Nushell
/// value. Every Nushell value gets `span`.
pub fn fleece_to_nu(value: CblValue<'_>, span: Span) -> Value {
    match value.get_type() {
        ValueType::Undefined | ValueType::Null => Value::nothing(span),
        ValueType::Bool => Value::bool(value.as_bool_or_false(), span),
        ValueType::Number => {
            if !value.is_integer() {
                Value::float(value.as_f64_or_0(), span)
            } else if value.is_unsigned() && value.as_u64_or_0() > i64::MAX as u64 {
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
                Value::int(value.as_i64_or_0(), span)
            }
        }
        ValueType::String => Value::string(value.as_string().unwrap_or_default(), span),
        ValueType::Data => Value::binary(value.as_data().unwrap_or_default().to_vec(), span),
        ValueType::Array => Value::list(
            value
                .as_array()
                .iter()
                .map(|item| fleece_to_nu(item, span))
                .collect(),
            span,
        ),
        ValueType::Dict => {
            let dict = value.as_dict();
            let mut record = Record::with_capacity(dict.count() as usize);
            let mut entries = dict.iter();
            while let Some((key, item)) = entries.next_ref() {
                record.push(key, fleece_to_nu(item, span));
            }
            Value::record(record, span)
        }
    }
}

/// Stores a Nushell value in a slot of a mutable Fleece dict or array, with its type.
///
/// `call_span` is where errors point to (closures, which can't be stored, are refused).
pub fn nu_to_fleece(value: &Value, slot: Slot<'_>, call_span: Span) -> Result<(), ShellError> {
    match value {
        Value::Bool { val, .. } => slot.put_bool(*val),
        Value::Int { val, .. } | Value::Duration { val, .. } => slot.put_i64(*val),
        Value::Filesize { val, .. } => slot.put_i64(val.get()),
        Value::Float { val, .. } => slot.put_f64(*val),
        Value::String { val, .. } | Value::Glob { val, .. } => slot.put_string(val),
        Value::Date { val, .. } => slot.put_string(val.to_string()),
        Value::Nothing { .. } | Value::Range { .. } => slot.put_null(),
        Value::Binary { val, .. } => slot.put_data(val),
        Value::CellPath { val, .. } => {
            let mut array = MutableArray::new();
            for member in &val.members {
                match member {
                    PathMember::String { val, .. } => array.append().put_string(val),
                    PathMember::Int { val, .. } => array.append().put_i64(*val as i64),
                }
            }
            slot.put_value(&array);
        }
        Value::List { vals, .. } => {
            let mut array = MutableArray::new();
            for item in vals {
                nu_to_fleece(item, array.append(), call_span)?;
            }
            slot.put_value(&array);
        }
        Value::Record { val, .. } => {
            slot.put_value(&record_to_dict(val, call_span)?);
        }
        Value::Custom { val, .. } => {
            let base = val.to_base_value(value.span())?;
            nu_to_fleece(&base, slot, call_span)?;
        }
        Value::Error { error, .. } => return Err(*error.clone()),
        Value::Closure { .. } => {
            return Err(ShellError::UnsupportedInput {
                msg: "closures can't be stored in a document".into(),
                input: "value originates from here".into(),
                msg_span: call_span,
                input_span: value.span(),
            });
        }
    }
    Ok(())
}

/// Converts a Nushell record to a mutable Fleece dict (the properties of a document).
pub fn record_to_dict(record: &Record, call_span: Span) -> Result<MutableDict, ShellError> {
    let mut dict = MutableDict::new();
    for (key, value) in record.iter() {
        nu_to_fleece(value, dict.at(key), call_span)?;
    }
    Ok(dict)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nu_protocol::{Filesize, record};

    fn span() -> Span {
        Span::test_data()
    }

    /// Nushell -> Fleece -> Nushell, through a one-property dict.
    fn round_trip(value: Value) -> Value {
        let dict = record_to_dict(&record! { "v" => value }, span()).expect("convert");
        fleece_to_nu(dict.get("v"), span())
    }

    #[test]
    fn scalars_keep_their_types() {
        assert_eq!(
            round_trip(Value::bool(true, span())),
            Value::bool(true, span())
        );
        assert_eq!(round_trip(Value::int(-42, span())), Value::int(-42, span()));
        assert_eq!(
            round_trip(Value::int(i64::MAX, span())),
            Value::int(i64::MAX, span())
        );
        assert_eq!(
            round_trip(Value::int(i64::MIN, span())),
            Value::int(i64::MIN, span())
        );
        // not representable as a 32-bit float: stored as a real double
        assert_eq!(
            round_trip(Value::float(3.1, span())),
            Value::float(3.1, span())
        );
        assert_eq!(
            round_trip(Value::float(1e300, span())),
            Value::float(1e300, span())
        );
        assert_eq!(round_trip(Value::nothing(span())), Value::nothing(span()));
        assert_eq!(
            round_trip(Value::string("héllo \"quoted\" \n wörld ✓", span())),
            Value::string("héllo \"quoted\" \n wörld ✓", span())
        );
        assert_eq!(
            round_trip(Value::string("", span())),
            Value::string("", span())
        );
    }

    #[test]
    fn nushell_only_types_map_to_their_closest_fleece_type() {
        assert_eq!(
            round_trip(Value::filesize(2048, span())),
            Value::int(2048, span())
        );
        assert_eq!(
            round_trip(Value::duration(5_000_000_000, span())),
            Value::int(5_000_000_000, span())
        );
        assert_eq!(
            round_trip(Value::glob("*.rs", false, span())),
            Value::string("*.rs", span())
        );
        let date = chrono::DateTime::parse_from_rfc3339("2026-11-30T10:00:00+01:00").unwrap();
        assert_eq!(
            round_trip(Value::date(date, span())),
            Value::string(date.to_string(), span())
        );
        let _ = Filesize::new(0);
    }

    #[test]
    fn binary_is_stored_as_fleece_data_not_as_numbers_or_text() {
        let bytes = vec![0u8, 255, 254, 128, b'a', 0];
        let dict = record_to_dict(
            &record! { "b" => Value::binary(bytes.clone(), span()) },
            span(),
        )
        .unwrap();
        assert_eq!(dict.get("b").get_type(), ValueType::Data);
        assert_eq!(
            fleece_to_nu(dict.get("b"), span()),
            Value::binary(bytes, span())
        );
    }

    #[test]
    fn nested_records_and_lists_are_stored_natively_not_as_json_text() {
        let doc = Value::test_record(record! {
            "name" => Value::test_string("Ada"),
            "tags" => Value::test_list(vec![Value::test_string("a"), Value::test_int(2), Value::test_nothing()]),
            "address" => Value::test_record(record! {
                "city" => Value::test_string("London"),
                "geo" => Value::test_list(vec![Value::test_float(51.5), Value::test_float(-0.12)]),
            }),
            "empty_list" => Value::test_list(vec![]),
            "empty_record" => Value::test_record(Record::new()),
        });
        let Value::Record { val: record, .. } = &doc else {
            unreachable!()
        };
        let dict = record_to_dict(record, span()).unwrap();

        // Stored as Fleece collections: this is what used to be a string of JSON text
        assert_eq!(dict.get("tags").get_type(), ValueType::Array);
        assert_eq!(dict.get("address").get_type(), ValueType::Dict);
        assert_eq!(
            dict.get("address").as_dict().get("geo").get_type(),
            ValueType::Array
        );
        assert_eq!(dict.get("tags").as_array().count(), 3);

        // ...and they come back as the same Nushell values (Fleece sorts keys, so compare by key)
        let back = fleece_to_nu(dict.as_dict().as_value(), span());
        let Value::Record { val: back, .. } = &back else {
            panic!("record expected")
        };
        for (key, expected) in record.iter() {
            assert_eq!(back.get(key), Some(expected), "property `{key}`");
        }
        assert_eq!(back.len(), record.len());
    }

    #[test]
    fn dicts_come_out_with_sorted_keys_like_the_json_they_replace() {
        let dict = record_to_dict(
            &record! { "b" => Value::test_int(2), "a" => Value::test_int(1), "c" => Value::test_int(3) },
            span(),
        )
        .unwrap();
        let Value::Record { val, .. } = fleece_to_nu(dict.as_dict().as_value(), span()) else {
            panic!()
        };
        assert_eq!(val.columns().collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn integers_above_i64_max_come_out_as_error_values_as_before() {
        use couchbase_lite::Encoder;
        let mut encoder = Encoder::new();
        encoder.write_u64(u64::MAX).unwrap();
        let fleece = encoder.finish().unwrap();
        assert!(matches!(
            fleece_to_nu(fleece.root(), span()),
            Value::Error { .. }
        ));

        // a u64 that does fit is a normal int
        let mut encoder = Encoder::new();
        encoder.write_u64(7).unwrap();
        let fleece = encoder.finish().unwrap();
        assert_eq!(fleece_to_nu(fleece.root(), span()), Value::int(7, span()));
    }

    #[test]
    fn missing_properties_and_cell_paths() {
        let dict = MutableDict::new();
        assert_eq!(
            fleece_to_nu(dict.get("nope"), span()),
            Value::nothing(span())
        );

        let path = Value::cell_path(
            nu_protocol::ast::CellPath {
                members: vec![
                    PathMember::string(
                        "a".into(),
                        false,
                        nu_protocol::casing::Casing::Sensitive,
                        span(),
                    ),
                    PathMember::int(3, false, span()),
                ],
            },
            span(),
        );
        assert_eq!(
            round_trip(path),
            Value::list(
                vec![Value::string("a", span()), Value::int(3, span())],
                span()
            )
        );
    }

    #[test]
    fn closures_and_error_values_are_refused() {
        let closure = Value::closure(
            nu_protocol::engine::Closure {
                block_id: nu_protocol::BlockId::new(0),
                captures: vec![],
            },
            span(),
        );
        let err = record_to_dict(&record! { "f" => closure }, span()).unwrap_err();
        assert!(
            matches!(err, ShellError::UnsupportedInput { .. }),
            "{err:?}"
        );

        let failed = Value::error(ShellError::NushellFailed { msg: "boom".into() }, span());
        let err = record_to_dict(&record! { "e" => failed }, span()).unwrap_err();
        assert!(matches!(err, ShellError::NushellFailed { .. }), "{err:?}");
    }

    #[test]
    fn failures_deep_in_a_value_are_reported() {
        let closure = Value::closure(
            nu_protocol::engine::Closure {
                block_id: nu_protocol::BlockId::new(0),
                captures: vec![],
            },
            span(),
        );
        let nested = Value::test_record(record! {
            "ok" => Value::test_int(1),
            "list" => Value::test_list(vec![Value::test_int(1), closure]),
        });
        let Value::Record { val, .. } = &nested else {
            unreachable!()
        };
        assert!(record_to_dict(val, span()).is_err());
    }
}
