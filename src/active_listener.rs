#[cfg(feature = "enterprise")]
use couchbase_lite::UrlEndpointListener;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// A P2P listener running on a background thread.
#[cfg(feature = "enterprise")]
pub struct ActiveListener {
    pub id: String,
    pub port: u16,
    pub collections: String,
    pub started_at: SystemTime,
    /// Send `()` to request the background thread to stop the listener.
    pub cancel_tx: mpsc::Sender<()>,
    /// The listener, kept alive by the background thread.
    pub listener: Arc<Mutex<UrlEndpointListener>>,
}
