//! Change watching: a stream of events when documents in a collection change, or when the
//! results of a live query change.
//!
//! Couchbase Lite calls the listeners on its own threads and the listener objects aren't `Send`,
//! so a dedicated thread owns the collection or query and its listener for as long as the stream
//! is being read. Events travel to the nushell stream through a bounded channel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use couchbase_lite::{Database, Query, QueryLanguage};
use nu_plugin::EngineInterface;
use nu_protocol::{LabeledError, PipelineData, Record, Span, Value};

use crate::context::CblContext;
use crate::ops::operations::DatabaseConnection;

/// Events waiting for the consumer. When the consumer is slower than the changes, the newest
/// events are dropped and an `overflow` event says so.
const EVENT_BUFFER: usize = 1024;

/// What to watch.
pub enum WatchTarget {
    /// Documents of a collection (scope, collection).
    Collection { scope: String, collection: String },
    /// The results of an N1QL query.
    Query(String),
}

pub struct WatchOperations;

impl DatabaseConnection for WatchOperations {}

/// Ends the watcher thread when the stream is dropped.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn event(kind: &str, span: Span, fields: Vec<(&str, Value)>) -> Value {
    let mut record = Record::new();
    record.push("type", Value::string(kind, span));
    for (name, value) in fields {
        record.push(name, value);
    }
    record.push(
        "timestamp",
        Value::string(chrono::Utc::now().to_rfc3339(), span),
    );
    Value::record(record, span)
}

impl WatchOperations {
    #[allow(clippy::too_many_arguments)]
    pub fn watch(
        engine: &EngineInterface,
        context: &CblContext,
        query: Option<String>,
        max_events: Option<usize>,
        timeout: Option<Duration>,
        heartbeat: Option<Duration>,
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
        let target = match query {
            Some(q) => WatchTarget::Query(crate::commands::utils::substitute_context_placeholders(
                &q, context,
            )),
            None => WatchTarget::Collection {
                scope: scope_name,
                collection: collection_name,
            },
        };

        let (event_tx, event_rx) = mpsc::sync_channel::<Value>(EVENT_BUFFER);
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let stop = Arc::new(AtomicBool::new(false));

        let thread_stop = Arc::clone(&stop);
        thread::spawn(move || watcher(database, target, event_tx, ready_tx, thread_stop, span));

        // Report setup problems (unknown collection, bad query) as an error, not as an event
        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                return Err(LabeledError::new("Can't watch for changes").with_label(message, span));
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                return Err(LabeledError::new("Can't watch for changes")
                    .with_label("the watcher did not start", span));
            }
        }

        let signals = engine.signals().clone();
        let guard = StopOnDrop(stop);
        let started = Instant::now();
        let mut delivered = 0usize;
        let mut last_sent = Instant::now();
        let stream = std::iter::from_fn(move || {
            let _keep_alive = &guard;
            loop {
                if max_events.is_some_and(|max| delivered >= max) {
                    return None;
                }
                if signals.interrupted() || timeout.is_some_and(|t| started.elapsed() >= t) {
                    return None;
                }
                match event_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(value) => {
                        delivered += 1;
                        last_sent = Instant::now();
                        return Some(value);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Writing is how the plugin learns that the reader went away (a killed job,\n                        // a closed pipe): without traffic the watcher would stay until the next change.
                        if heartbeat.is_some_and(|h| last_sent.elapsed() >= h) {
                            last_sent = Instant::now();
                            return Some(event("heartbeat", span, vec![]));
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                }
            }
        });
        Ok(PipelineData::ListStream(
            nu_protocol::ListStream::new(stream, span, engine.signals().clone()),
            None,
        ))
    }
}

/// Owns the listener until `stop` is set.
fn watcher(
    database: Database,
    target: WatchTarget,
    events: mpsc::SyncSender<Value>,
    ready: mpsc::Sender<Result<(), String>>,
    stop: Arc<AtomicBool>,
    span: Span,
) {
    // Keep the listener objects alive in this scope
    let _collection;
    let _collection_listener;
    let _query;
    let _query_listener;

    match target {
        WatchTarget::Collection { scope, collection } => {
            let found = database
                .scope(scope.clone())
                .map_err(|e| format!("scope error: {e}"))
                .and_then(|s| s.ok_or_else(|| format!("scope '{scope}' not found")))
                .and_then(|s| {
                    s.collection(collection.clone())
                        .map_err(|e| format!("collection error: {e}"))
                        .and_then(|c| {
                            c.ok_or_else(|| format!("collection '{scope}.{collection}' not found"))
                        })
                });
            let mut found = match found {
                Ok(c) => c,
                Err(message) => {
                    let _ = ready.send(Err(message));
                    return;
                }
            };
            let tx = events.clone();
            _collection_listener = found.add_listener(Box::new(move |changed, doc_ids| {
                let value = event(
                    "change",
                    span,
                    vec![
                        ("collection", Value::string(changed.full_name(), span)),
                        (
                            "doc_ids",
                            Value::list(
                                doc_ids
                                    .into_iter()
                                    .map(|id| Value::string(id, span))
                                    .collect(),
                                span,
                            ),
                        ),
                    ],
                );
                send(&tx, value, span);
            }));
            _collection = found;
        }
        WatchTarget::Query(text) => {
            let mut query = match Query::new(&database, QueryLanguage::N1QL, &text) {
                Ok(q) => q,
                Err(e) => {
                    let _ = ready.send(Err(format!("invalid query: {e}")));
                    return;
                }
            };
            let tx = events.clone();
            _query_listener = query.add_listener(Box::new(move |q, token| {
                let value = match q.copy_current_results(token) {
                    Ok(mut results) => {
                        let mut rows = Vec::new();
                        while let Some(row) = results.next_row() {
                            rows.push(crate::fleece_nu::fleece_to_nu(
                                row.as_dict().as_value(),
                                span,
                            ));
                        }
                        event("results", span, vec![("rows", Value::list(rows, span))])
                    }
                    Err(e) => event(
                        "error",
                        span,
                        vec![("message", Value::string(e.to_string(), span))],
                    ),
                };
                send(&tx, value, span);
            }));
            _query = query;
        }
    }

    let _ = ready.send(Ok(()));
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(50));
    }
    // Dropping the listeners removes them; the channel closes when `events` drops
}

/// Called on Couchbase Lite's threads: never block them.
fn send(tx: &mpsc::SyncSender<Value>, value: Value, span: Span) {
    if let Err(mpsc::TrySendError::Full(_)) = tx.try_send(value) {
        let _ = tx.try_send(event(
            "overflow",
            span,
            vec![(
                "message",
                Value::string("events were dropped: the reader is too slow", span),
            )],
        ));
    }
}
