//! Built-in conflict resolution strategies for replications (`--conflict-resolver`).
//!
//! A replication conflict happens when a document changed on both sides since they last synced.
//! The strategy picks which revision to keep.

use crate::fleece_nu::{fleece_to_nu, record_to_dict};
use couchbase_lite::{ConflictResolver, Document};
use nu_plugin::EngineInterface;
use nu_protocol::{LabeledError, Span, Spanned, Value, engine::Closure, record};
use std::sync::Arc;

/// Which revision of a conflicting document to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    /// Keep the local revision (what Couchbase Lite does without a resolver).
    Local,
    /// Keep the remote revision.
    Remote,
    /// Keep the revision saved last; a tie, or a revision without a timestamp, keeps the local one.
    /// A deletion never beats a revision that still exists.
    Newest,
    /// Delete the document.
    Delete,
}

/// The outcome of a resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Local,
    Remote,
    Delete,
}

impl ConflictStrategy {
    pub const NAMES: &'static str = "local, remote, newest, delete";

    pub fn parse(value: &str, span: Span) -> Result<Self, LabeledError> {
        match value {
            "local" => Ok(Self::Local),
            "remote" => Ok(Self::Remote),
            "newest" => Ok(Self::Newest),
            "delete" => Ok(Self::Delete),
            other => Err(LabeledError::new("Invalid --conflict-resolver").with_label(
                format!("'{other}' is not a strategy, use one of: {}", Self::NAMES),
                span,
            )),
        }
    }

    /// Chooses a revision. `local` and `remote` are the revisions' timestamps, `None` for a
    /// revision that was deleted.
    pub fn decide(self, local: Option<u64>, remote: Option<u64>) -> Pick {
        match self {
            Self::Local => Pick::Local,
            Self::Remote => Pick::Remote,
            Self::Delete => Pick::Delete,
            Self::Newest => match (local, remote) {
                (Some(l), Some(r)) => {
                    if r > l {
                        Pick::Remote
                    } else {
                        Pick::Local
                    }
                }
                (Some(_), None) => Pick::Local,
                (None, Some(_)) => Pick::Remote,
                (None, None) => Pick::Delete,
            },
        }
    }

    /// The Couchbase Lite resolver for this strategy. It returns the local or remote revision
    /// it was given (or none to delete), so it never creates documents of its own.
    pub fn resolver(self) -> ConflictResolver {
        Box::new(move |_id, local, remote| {
            let pick = self.decide(
                local.as_ref().map(|d| d.timestamp()),
                remote.as_ref().map(|d| d.timestamp()),
            );
            match pick {
                Pick::Local => local,
                Pick::Remote => remote,
                Pick::Delete => None,
            }
        })
    }
}

/// How conflicts are resolved: a built-in strategy, or a Nushell closure.
#[derive(Debug, Clone)]
pub enum ConflictChoice {
    Strategy(ConflictStrategy),
    /// Evaluated by the Nushell engine for every conflict. A closure only works while the command
    /// that was given it is still running, so it is limited to commands that wait for the
    /// replication (see [`ConflictChoice::require_waiting`]).
    Closure(Spanned<Closure>),
}

impl ConflictChoice {
    /// The error to give when a closure is used by a command that returns before the
    /// replication ends.
    pub fn require_waiting(&self, how: &str, span: Span) -> Result<(), LabeledError> {
        match self {
            Self::Strategy(_) => Ok(()),
            Self::Closure(_) => Err(LabeledError::new("A closure can't resolve conflicts here")
                .with_label(
                    format!(
                        "the closure can only run while this command runs, but it returns right away. {how}"
                    ),
                    span,
                )),
        }
    }
}

/// Parses the optional `--conflict-resolver` value: a strategy name or a closure.
pub fn parse_choice(
    value: Option<Value>,
    span: Span,
) -> Result<Option<ConflictChoice>, LabeledError> {
    let value_span = value.as_ref().map_or(span, |v| v.span());
    match value {
        None => Ok(None),
        Some(Value::Closure { val, .. }) => Ok(Some(ConflictChoice::Closure(Spanned {
            item: *val,
            span: value_span,
        }))),
        Some(Value::String { val, .. }) => Ok(Some(ConflictChoice::Strategy(
            ConflictStrategy::parse(val.trim(), value_span)?,
        ))),
        Some(other) => Err(LabeledError::new("Invalid --conflict-resolver").with_label(
            format!(
                "expected a strategy ({}) or a closure, got {}",
                ConflictStrategy::NAMES,
                other.get_type()
            ),
            span,
        )),
    }
}

/// Where problems with a closure resolver are reported (the replication goes on with the local
/// revision when the closure fails).
pub type ErrorSink = Arc<dyn Fn(String) + Send + Sync>;

/// The argument of a resolver closure: the revisions' properties and timestamps (nanoseconds
/// since the Unix epoch), `null` for a revision that was deleted.
fn conflict_record(
    id: &str,
    local: Option<&Document>,
    remote: Option<&Document>,
    span: Span,
) -> Value {
    let properties = |d: Option<&Document>| {
        d.map_or(Value::nothing(span), |d| {
            fleece_to_nu(d.properties().as_value(), span)
        })
    };
    let timestamp = |d: Option<&Document>| {
        d.map_or(Value::nothing(span), |d| {
            Value::int(d.timestamp() as i64, span)
        })
    };
    Value::record(
        record! {
            "id" => Value::string(id, span),
            "local" => properties(local),
            "remote" => properties(remote),
            "local_timestamp" => timestamp(local),
            "remote_timestamp" => timestamp(remote),
        },
        span,
    )
}

/// What the closure's result means.
fn resolve_from_value(
    result: Value,
    local: Option<Document>,
    remote: Option<Document>,
) -> Result<Option<Document>, String> {
    let result_span = result.span();
    match result {
        Value::String { val, .. } => match val.as_str() {
            "local" => Ok(local),
            "remote" => Ok(remote),
            "delete" => Ok(None),
            other => Err(format!(
                "'{other}' is not a choice, return local, remote, delete or a record"
            )),
        },
        Value::Record { val, .. } => {
            // The merged document is a copy of a revision with the record as its properties.
            let base = local
                .as_ref()
                .or(remote.as_ref())
                .ok_or("both revisions are deleted")?;
            let properties = record_to_dict(&val, result_span).map_err(|e| e.to_string())?;
            let mut merged = base.mutable_copy();
            merged.set_properties(&properties);
            Ok(Some(merged))
        }
        other => Err(format!(
            "return local, remote, delete or a record with the merged properties, not {}",
            other.get_type()
        )),
    }
}

/// A resolver that asks `closure` which revision to keep, or for the merged document.
///
/// The closure gets `{id, local, remote, local_timestamp, remote_timestamp}` and returns
/// `"local"`, `"remote"`, `"delete"`, or a record: the merged document's properties. When it
/// fails or returns anything else the local revision is kept and the problem goes to `errors`.
pub fn closure_resolver(
    engine: &EngineInterface,
    closure: Spanned<Closure>,
    errors: ErrorSink,
) -> ConflictResolver {
    let engine = engine.clone();
    Box::new(move |id, local, remote| {
        let argument = conflict_record(id, local.as_ref(), remote.as_ref(), closure.span);
        let fallback = local.clone();
        let outcome = engine
            .eval_closure(&closure, vec![argument], None)
            .map_err(|e| e.to_string())
            .and_then(|value| resolve_from_value(value, local, remote));
        match outcome {
            Ok(document) => document,
            Err(problem) => {
                errors(format!(
                    "conflict in '{id}' kept the local revision: {problem}"
                ));
                fallback
            }
        }
    })
}

/// Sets the choice as the resolver of every collection being replicated.
pub fn apply(
    collections: &mut [couchbase_lite::ReplicationCollection],
    choice: Option<&ConflictChoice>,
    engine: &EngineInterface,
    errors: &ErrorSink,
) {
    for collection in collections {
        collection.conflict_resolver = match choice {
            None => continue,
            Some(ConflictChoice::Strategy(s)) => Some(s.resolver()),
            Some(ConflictChoice::Closure(c)) => {
                Some(closure_resolver(engine, c.clone(), Arc::clone(errors)))
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_four_strategies_and_rejects_others() {
        let span = Span::unknown();
        for (name, expected) in [
            ("local", ConflictStrategy::Local),
            ("remote", ConflictStrategy::Remote),
            ("newest", ConflictStrategy::Newest),
            ("delete", ConflictStrategy::Delete),
        ] {
            assert_eq!(ConflictStrategy::parse(name, span).unwrap(), expected);
        }
        let err = ConflictStrategy::parse("merge", span).unwrap_err();
        assert!(format!("{err:?}").contains("local, remote, newest, delete"));
        assert!(parse_choice(None, span).unwrap().is_none());
        assert!(matches!(
            parse_choice(Some(Value::string(" remote ", span)), span).unwrap(),
            Some(ConflictChoice::Strategy(ConflictStrategy::Remote))
        ));
        // Neither a strategy name nor a closure
        assert!(parse_choice(Some(Value::int(3, span)), span).is_err());
    }

    fn doc(value: i64) -> Document {
        let mut doc = Document::new_with_id("d");
        doc.mutable_properties().at("v").put_i64(value);
        doc
    }

    fn value_of(doc: &Document) -> i64 {
        doc.properties().get("v").as_i64_or_0()
    }

    #[test]
    fn closure_results_choose_a_revision_or_delete() {
        let span = Span::unknown();
        let pick = |v: &str| {
            resolve_from_value(Value::string(v, span), Some(doc(1)), Some(doc(2))).unwrap()
        };
        assert_eq!(value_of(&pick("local").unwrap()), 1);
        assert_eq!(value_of(&pick("remote").unwrap()), 2);
        assert!(pick("delete").is_none());
        // choosing a revision that was deleted deletes the document
        let gone = resolve_from_value(Value::string("remote", span), Some(doc(1)), None).unwrap();
        assert!(gone.is_none());
    }

    #[test]
    fn a_record_becomes_the_merged_document() {
        let span = Span::unknown();
        let merged = resolve_from_value(
            Value::record(
                record! { "v" => Value::int(99, span), "extra" => Value::bool(true, span) },
                span,
            ),
            Some(doc(1)),
            Some(doc(2)),
        )
        .unwrap()
        .unwrap();
        assert_eq!(value_of(&merged), 99);
        assert!(merged.properties().get("extra").as_bool_or_false());
        // The revisions the replicator gave us are untouched
        let local = doc(1);
        let _ = resolve_from_value(
            Value::record(record! { "v" => Value::int(5, span) }, span),
            Some(local.clone()),
            None,
        );
        assert_eq!(value_of(&local), 1);
    }

    #[test]
    fn other_closure_results_are_reported_as_problems() {
        let span = Span::unknown();
        for bad in [
            Value::nothing(span),
            Value::int(1, span),
            Value::string("both", span),
        ] {
            assert!(resolve_from_value(bad, Some(doc(1)), Some(doc(2))).is_err());
        }
        // a record needs a revision to copy
        assert!(resolve_from_value(Value::record(record! {}, span), None, None).is_err());
    }

    #[test]
    fn a_closure_is_a_choice_that_must_be_waited_for() {
        let span = Span::unknown();
        let closure = Value::closure(
            Closure {
                block_id: nu_protocol::BlockId::new(0),
                captures: vec![],
            },
            span,
        );
        let choice = parse_choice(Some(closure), span).unwrap().unwrap();
        assert!(matches!(choice, ConflictChoice::Closure(_)));
        assert!(choice.require_waiting("use --wait", span).is_err());
        assert!(
            ConflictChoice::Strategy(ConflictStrategy::Local)
                .require_waiting("use --wait", span)
                .is_ok()
        );
    }

    #[test]
    fn fixed_strategies_ignore_the_revisions() {
        for (l, r) in [
            (Some(1), Some(2)),
            (Some(2), Some(1)),
            (None, Some(1)),
            (Some(1), None),
        ] {
            assert_eq!(ConflictStrategy::Local.decide(l, r), Pick::Local);
            assert_eq!(ConflictStrategy::Remote.decide(l, r), Pick::Remote);
            assert_eq!(ConflictStrategy::Delete.decide(l, r), Pick::Delete);
        }
    }

    #[test]
    fn newest_keeps_the_latest_revision() {
        let newest = ConflictStrategy::Newest;
        assert_eq!(newest.decide(Some(10), Some(20)), Pick::Remote);
        assert_eq!(newest.decide(Some(20), Some(10)), Pick::Local);
        // A tie keeps the local revision
        assert_eq!(newest.decide(Some(10), Some(10)), Pick::Local);
    }

    #[test]
    fn newest_never_lets_a_deletion_beat_a_live_revision() {
        let newest = ConflictStrategy::Newest;
        assert_eq!(newest.decide(None, Some(5)), Pick::Remote);
        assert_eq!(newest.decide(Some(5), None), Pick::Local);
        assert_eq!(newest.decide(None, None), Pick::Delete);
    }
}
