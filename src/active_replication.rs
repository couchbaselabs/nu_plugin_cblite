use couchbase_lite::{Database, Replicator};
use std::sync::mpsc;
use std::time::SystemTime;

/// A replication running on a background thread.
pub struct ActiveReplication {
    pub id: String,
    pub target: String,
    pub direction: String,
    pub collections: String,
    pub continuous: bool,
    pub started_at: SystemTime,
    /// Send `()` to request cancellation of the background thread.
    pub cancel_tx: mpsc::Sender<()>,
    /// The replicator, wrapped so the background thread can call stop().
    pub replicator: std::sync::Arc<std::sync::Mutex<Replicator>>,
    /// Source database kept alive for the replicator's lifetime (db-to-db only).
    pub _source_db: Option<Database>,
    /// Target database kept alive for the replicator's lifetime (db-to-db only).
    pub _target_db: Option<Database>,
}
