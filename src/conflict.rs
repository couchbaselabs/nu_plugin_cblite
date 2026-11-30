//! Built-in conflict resolution strategies for replications (`--conflict-resolver`).
//!
//! A replication conflict happens when a document changed on both sides since they last synced.
//! The strategy picks which revision to keep.

use couchbase_lite::ConflictResolver;
use nu_protocol::{LabeledError, Span};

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

/// Parses the optional `--conflict-resolver` value.
pub fn parse_strategy(
    value: Option<String>,
    span: Span,
) -> Result<Option<ConflictStrategy>, LabeledError> {
    value
        .map(|v| ConflictStrategy::parse(v.trim(), span))
        .transpose()
}

/// Sets the strategy as the resolver of every collection being replicated.
pub fn apply(
    collections: &mut [couchbase_lite::ReplicationCollection],
    strategy: Option<ConflictStrategy>,
) {
    if let Some(strategy) = strategy {
        for collection in collections {
            collection.conflict_resolver = Some(strategy.resolver());
        }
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
        assert_eq!(parse_strategy(None, span).unwrap(), None);
        assert_eq!(
            parse_strategy(Some(" remote ".into()), span).unwrap(),
            Some(ConflictStrategy::Remote)
        );
    }

    #[test]
    fn fixed_strategies_ignore_the_revisions() {
        for (l, r) in [(Some(1), Some(2)), (Some(2), Some(1)), (None, Some(1)), (Some(1), None)] {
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
