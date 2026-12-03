//! Replication operations for CouchbaseLite plugin
//!
//! This module handles all replication-related operations including starting,
//! stopping, and configuring data synchronization between databases.

use crate::active_replication::ActiveReplication;
use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;
use couchbase_lite::collection::CollectionChangeListener;
#[cfg(feature = "enterprise")]
use couchbase_lite::database::{EncryptionAlgorithm, EncryptionKey};
use couchbase_lite::{
    Database, DatabaseConfiguration, Direction, ReplicatedDocumentListener, Replicator,
    ReplicatorActivityLevel, ReplicatorChangeListener, ReplicatorProgress, ReplicatorStatus,
};
#[cfg(feature = "enterprise")]
use couchbase_lite::{ListenerConfiguration, UrlEndpointListener};
use nu_plugin::{EngineInterface, EvaluatedCall};
use nu_protocol::{LabeledError, PipelineData, ShellError, SignalAction, Span, Value, record};
use std::collections::HashMap;
use std::fmt::format;
use std::io::{Write, stdin, stdout};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime};

use chrono::Utc;
use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind,
    poll,
};
use log::info;
use std::io::stderr;
use std::thread::sleep;

/// Terminal management

#[derive(Clone)]
struct EventTypeFilter {
    listen_focus: bool,
    listen_key: bool,
    listen_mouse: bool,
    listen_paste: bool,
    listen_resize: bool,
}

impl EventTypeFilter {
    fn none() -> EventTypeFilter {
        EventTypeFilter {
            listen_focus: false,
            listen_key: false,
            listen_mouse: false,
            listen_paste: false,
            listen_resize: false,
        }
    }

    fn all() -> EventTypeFilter {
        EventTypeFilter {
            listen_focus: true,
            listen_key: true,
            listen_mouse: true,
            listen_paste: true,
            listen_resize: true,
        }
    }

    fn from_value(value: Value, head: Span) -> Result<EventTypeFilter, ShellError> {
        if let Value::List { vals, .. } = value {
            let mut filter = Self::none();
            for event_type in vals {
                let span = event_type.span();
                if let Value::String { val, .. } = event_type {
                    match val.as_str() {
                        "focus" => filter.listen_focus = true,
                        "key" => filter.listen_key = true,
                        "mouse" => filter.listen_mouse = true,
                        "paste" => filter.listen_paste = true,
                        "resize" => filter.listen_resize = true,
                        _ => return Err(Self::wrong_type_error(head, val.as_str(), span)),
                    }
                } else {
                    return Err(Self::bad_list_error(head, &event_type));
                }
            }
            Ok(filter)
        } else {
            Err(Self::bad_list_error(head, &value))
        }
    }

    fn wrong_type_error(head: Span, val: &str, val_span: Span) -> ShellError {
        ShellError::UnsupportedInput {
            msg: format!("{val} is not a valid event type"),
            input: "value originates from here".into(),
            msg_span: head,
            input_span: val_span,
        }
    }

    fn bad_list_error(head: Span, value: &Value) -> ShellError {
        ShellError::UnsupportedInput {
            msg: "--types expects a list of strings".to_string(),
            input: "value originates from here".into(),
            msg_span: head,
            input_span: value.span(),
        }
    }

    /// Enable capturing of all events allowed by this filter.
    /// Call [`DeferredConsoleRestore::restore`] when done capturing events to restore
    /// console state
    fn enable_events(&self, span: Span) -> Result<DeferredConsoleRestore, ShellError> {
        if self.listen_mouse {
            crossterm::execute!(stdout(), EnableMouseCapture)
                .map_err(|err| LabeledError::new("err, span, None"))?;
        }

        if self.listen_paste {
            crossterm::execute!(stdout(), EnableBracketedPaste)
                .map_err(|err| LabeledError::new("err, span, None"))?;
        }

        if self.listen_focus {
            crossterm::execute!(stdout(), crossterm::event::EnableFocusChange)
                .map_err(|err| LabeledError::new("err, span, None"))?;
        }

        Ok(DeferredConsoleRestore {
            setup_event_types: self.clone(),
        })
    }
}

/// Promise to disable all event capturing previously enabled by [`EventTypeFilter::enable_events`]
struct DeferredConsoleRestore {
    setup_event_types: EventTypeFilter,
}

impl DeferredConsoleRestore {
    /// Disable all event capturing flags set up by [`EventTypeFilter::enable_events`]
    fn restore(self) {
        if self.setup_event_types.listen_mouse {
            let _ = crossterm::execute!(stdout(), DisableMouseCapture);
        }

        if self.setup_event_types.listen_paste {
            let _ = crossterm::execute!(stdout(), DisableBracketedPaste);
        }

        if self.setup_event_types.listen_focus {
            let _ = crossterm::execute!(stdout(), DisableFocusChange);
        }
    }
}

fn get_event_type_filter(head: Span) -> Result<EventTypeFilter, ShellError> {
    let event_type_filter = Some(Value::list(vec![Value::string("key", head)], head))
        .map(|list| EventTypeFilter::from_value(list, head))
        .transpose()?
        .unwrap_or_else(EventTypeFilter::all);
    Ok(event_type_filter)
}

/// The certificate and private key files a client presents to a listener that asks for client
/// certificates (`cbl listener start --client-ca`).
#[derive(Debug, Clone)]
pub struct ClientCertFiles {
    pub cert: String,
    pub key: String,
    pub key_password: Option<String>,
}

impl ClientCertFiles {
    /// Reads `--client-cert`, `--client-key` and `--client-key-password`; they go together. The
    /// file paths are resolved against the user's current directory.
    pub fn from_call(
        engine: &EngineInterface,
        call: &EvaluatedCall,
    ) -> Result<Option<Self>, LabeledError> {
        let resolve = |p: String| crate::paths::resolve_path(engine, &p);
        let cert = call.get_flag::<String>("client-cert")?.map(resolve);
        let key = call.get_flag::<String>("client-key")?.map(resolve);
        let key_password = call.get_flag::<String>("client-key-password")?;
        match (cert, key) {
            (None, None) if key_password.is_none() => Ok(None),
            (Some(cert), Some(key)) => Ok(Some(Self {
                cert,
                key,
                key_password,
            })),
            _ => Err(
                LabeledError::new("--client-cert and --client-key go together")
                    .with_label("give the client certificate and its private key", call.head),
            ),
        }
    }

    /// The authenticator that presents this certificate.
    #[cfg(feature = "enterprise")]
    fn authenticator(&self, span: Span) -> Result<couchbase_lite::Authenticator, LabeledError> {
        let identity = crate::listener_security::load_identity(
            &self.cert,
            &self.key,
            self.key_password.as_deref(),
            span,
        )?;
        Ok(couchbase_lite::Authenticator::create_certificate(&identity))
    }

    #[cfg(not(feature = "enterprise"))]
    fn authenticator(&self, span: Span) -> Result<couchbase_lite::Authenticator, LabeledError> {
        Err(
            LabeledError::new("Client certificates need the enterprise edition")
                .with_label("this build is the community edition", span),
        )
    }
}

/// Replication management operations
pub struct ReplicationOperations;

impl ReplicationOperations {
    /// Start replication with optional database parameters that take precedence over context
    pub fn start_replication_with_params(
        engine: &EngineInterface,
        context: &CblContext,
        target_name: Option<String>,
        admin_target_name: Option<String>,
        direction: String,
        sync_database: String,
        heartbeat: Option<i64>,
        auto_purge: bool,
        continuous: bool,
        collections_str: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        target_url: Option<String>,
        target_username: Option<String>,
        target_password: Option<String>,
        pinned_cert: Option<String>,
        trusted_certs: Option<Vec<String>>,
        accept_self_signed: bool,
        client_cert: Option<ClientCertFiles>,
        conflict: Option<crate::conflict::ConflictChoice>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // Validate direction
        let direction = Self::validate_direction(&direction)?;
        // This command returns while the replication goes on, so a closure couldn't be run
        if let Some(choice) = &conflict {
            choice.require_waiting("Use `cbl replication watch`, which stays running, to resolve conflicts with a closure", span)?;
        }

        // Determine which database to use
        let database = if let (Some(name), Some(path)) = (db_name, db_path) {
            // Create new database connection with provided parameters
            use couchbase_lite::{Database, DatabaseConfiguration};
            use std::path::Path;

            #[cfg(feature = "enterprise")]
            let encryption_key = if let (Some(key)) = (_encryption_key.clone()) {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {
                None
            };

            let db_path_obj = Path::new(&path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                encryption_key: Default::default(),
            };
            Database::open(name.as_str(), Some(config)).map_err(|e| {
                LabeledError::new("Failed to open specified database")
                    .with_label(format!("Database error: {}", e), span)
            })?
        } else {
            // Use context database
            context.get_active_database()
                .ok_or_else(|| LabeledError::new("No active database in context")
                    .with_label("Provide database parameters or use 'cbl-cbm use <database>' to select a database", span))?
        };

        // Parse collections and create replication collections
        let mut replication_collections =
            Self::parse_collections_with_params(&database, &collections_str)?;
        let no_report: crate::conflict::ErrorSink = Arc::new(|_| {});
        crate::conflict::apply(
            &mut replication_collections,
            conflict.as_ref(),
            engine,
            &no_report,
        );

        if replication_collections.is_empty() {
            return Err(LabeledError::new(
                "At least one collection must be specified",
            ));
        }

        // Create endpoint and authenticator based on provided parameters
        if let Some(url) = target_url {
            // Use provided target_url for endpoint
            let endpoint = Self::create_endpoint(&url, sync_database).map_err(|e| {
                LabeledError::new("Failed to create endpoint")
                    .with_label(format!("Endpoint error: {}", e), span)
            })?;
            // Capture the full URL (with database path appended) before endpoint is moved.
            let full_url = endpoint.url.clone().unwrap_or_else(|| url.clone());

            // Create authenticator from provided credentials or use anonymous
            let auth = if let Some(files) = &client_cert {
                if target_username.is_some() || target_password.is_some() {
                    return Err(LabeledError::new(
                        "A client certificate and a password can't be combined",
                    )
                    .with_label("authenticate with one or the other", span));
                }
                Some(files.authenticator(span)?)
            } else if let (Some(username), Some(password)) = (target_username, target_password) {
                Some(couchbase_lite::Authenticator::create_password(
                    &username, &password,
                ))
            } else {
                None // Anonymous authentication
            };

            // Load SSL certificates from parameters for URL-based replication
            // (relative paths are relative to the directory the user is in)
            let pinned_cert_data = if let Some(cert_path) = pinned_cert {
                Some(Self::load_certificate(&crate::paths::resolve_path(
                    engine, &cert_path,
                ))?)
            } else {
                None
            };

            let trusted_certs_data = if let Some(cert_paths) = trusted_certs {
                let cert_paths: Vec<String> = cert_paths
                    .iter()
                    .map(|p| crate::paths::resolve_path(engine, p))
                    .collect();
                let cert_data_list = Self::load_trusted_certificates(&cert_paths)?;
                let total_size: usize = cert_data_list.iter().map(|cert| cert.len()).sum();
                let mut combined_certs = Vec::with_capacity(total_size);
                for cert_data in cert_data_list {
                    combined_certs.extend(cert_data);
                }
                Some(combined_certs)
            } else {
                None
            };

            // Create replicator configuration for URL-based replication with SSL
            let config = Self::create_replication_config(
                endpoint,
                &direction,
                continuous,
                !auto_purge,
                heartbeat.unwrap_or(300) as u32,
                auth,
                replication_collections,
                pinned_cert_data,
                trusted_certs_data,
                accept_self_signed,
            )?;

            // Create and start replicator
            let mut replicator =
                couchbase_lite::Replicator::new(config, Self::create_replication_context())
                    .map_err(|e| {
                        LabeledError::new(format!("Failed to create replicator: {}", e))
                    })?;

            let callback: ReplicatorChangeListener =
                Box::new(move |status| match status.activity {
                    ReplicatorActivityLevel::Stopped => {
                        eprintln!("Status changed to Stopped");
                        stderr().flush().unwrap();
                        info!("status changed to stopped")
                    }
                    ReplicatorActivityLevel::Offline => {
                        eprintln!("Status changed to Offline");
                        stderr().flush().unwrap();
                        info!("status changed to Offline")
                    }
                    ReplicatorActivityLevel::Connecting => {
                        eprintln!("Status changed to Connecting");
                        stderr().flush().unwrap();
                        info!("status changed to Connecting")
                    }
                    ReplicatorActivityLevel::Idle => {
                        eprintln!("Status changed to Idle");
                        stderr().flush().unwrap();
                        info!("status changed to Idle")
                    }
                    ReplicatorActivityLevel::Busy => {
                        eprintln!("Status changed to Busy");
                        stderr().flush().unwrap();
                        info!("status changed to Busy")
                    }
                });

            let doc_callback: ReplicatedDocumentListener = Box::new(move |direction, docs| {
                match direction {
                    Direction::Pulled => {
                        eprintln!("Pulling from target");
                    }
                    Direction::Pushed => {
                        eprintln!("Syncing to target");
                    }
                }
                docs.iter().for_each(|doc| eprintln!("Syncing {}", doc.id))
            });
            let mut replicator = replicator.add_change_listener(callback);
            let mut replicator = replicator.add_document_listener(doc_callback);

            replicator.start(false);

            // Hand off to background thread and return immediately.
            return Self::register_and_spawn(
                &full_url,
                &direction,
                replicator,
                &collections_str,
                continuous,
                Arc::clone(&context.active_replicators),
                span,
            );
        };

        // Get sync info from context
        let sync_info = if let Some(t) = target_name {
            Self::get_sync_info(context, t.as_str())?
        } else if let Some(t) = admin_target_name {
            Self::get_admin_sync_info(context, t.as_str())?
        } else {
            return Err(LabeledError::new("Failed to find Sync Info").with_label(
                "Try using a registered sync or endpoint/username/password triplet",
                span,
            ));
        };

        let endpoint = Self::create_endpoint(&sync_info.endpoint, sync_database).map_err(|e| {
            LabeledError::new("Failed to create endpoint")
                .with_label(format!("Endpoint error: {}", e), span)
        })?;

        let auth = Self::create_authenticator(&sync_info);

        // Extract endpoint URL before moving endpoint
        let endpoint_url = endpoint.url.as_ref().map(|u| u.clone()).unwrap_or_default();

        // Load SSL certificates from parameters or config
        let (pinned_cert_data, trusted_certs_data, accept_self_signed_certs) =
            if pinned_cert.is_some() || trusted_certs.is_some() || accept_self_signed {
                // Use provided SSL parameters
                // (relative paths are relative to the directory the user is in)
                let pinned_cert_data = if let Some(cert_path) = pinned_cert {
                    Some(Self::load_certificate(&crate::paths::resolve_path(
                        engine, &cert_path,
                    ))?)
                } else {
                    None
                };

                let trusted_certs_data = if let Some(cert_paths) = trusted_certs {
                    let cert_paths: Vec<String> = cert_paths
                        .iter()
                        .map(|p| crate::paths::resolve_path(engine, p))
                        .collect();
                    let cert_data_list = Self::load_trusted_certificates(&cert_paths)?;
                    let total_size: usize = cert_data_list.iter().map(|cert| cert.len()).sum();
                    let mut combined_certs = Vec::with_capacity(total_size);
                    for cert_data in cert_data_list {
                        combined_certs.extend(cert_data);
                    }
                    Some(combined_certs)
                } else {
                    None
                };

                (pinned_cert_data, trusted_certs_data, accept_self_signed)
            } else {
                // Fall back to config-based SSL certificates
                Self::load_ssl_certificates(&sync_info)?
            };

        // Create replicator configuration
        let config = Self::create_replication_config(
            endpoint,
            &direction,
            continuous,
            !auto_purge,
            heartbeat.unwrap_or(300) as u32,
            auth,
            replication_collections,
            pinned_cert_data,
            trusted_certs_data,
            accept_self_signed_certs,
        )?;

        // Create and start replicator
        let mut replicator =
            couchbase_lite::Replicator::new(config, Self::create_replication_context())
                .map_err(|e| LabeledError::new(format!("Failed to create replicator: {}", e)))?;

        replicator.start(false);

        // Hand off to background thread and return immediately.
        Self::register_and_spawn(
            &endpoint_url,
            &direction,
            replicator,
            &collections_str,
            continuous,
            Arc::clone(&context.active_replicators),
            span,
        )
    }

    /// Start a replication and return a ListStream of document and status events.
    ///
    /// Each item in the stream is a Nu record with a `type` field:
    ///   - `{type: "document", id, direction, error}`
    ///   - `{type: "status", activity, progress_fraction, doc_count, timestamp}`
    ///
    /// The stream ends when the replication reaches Stopped/Offline or the
    /// caller interrupts it.
    pub fn watch_replication(
        engine: &EngineInterface,
        context: &CblContext,
        target_name: Option<String>,
        admin_target_name: Option<String>,
        direction: String,
        sync_database: String,
        heartbeat: Option<i64>,
        auto_purge: bool,
        continuous: bool,
        collections_str: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        target_url: Option<String>,
        target_username: Option<String>,
        target_password: Option<String>,
        pinned_cert: Option<String>,
        trusted_certs: Option<Vec<String>>,
        accept_self_signed: bool,
        client_cert: Option<ClientCertFiles>,
        conflict: Option<crate::conflict::ConflictChoice>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let direction_str = Self::validate_direction(&direction)?;
        // Stream events go through this channel to the Nu ListStream iterator. It is bounded to
        // avoid unbounded memory growth if the consumer is slow.
        let (event_tx, event_rx) = mpsc::sync_channel::<Value>(256);
        // Problems with a closure resolver are events too
        let conflict_tx = event_tx.clone();
        let conflict_report: crate::conflict::ErrorSink = Arc::new(move |problem| {
            let _ = conflict_tx.send(Value::record(
                nu_protocol::record! {
                    "type" => Value::string("conflict_resolver_error", span),
                    "error" => Value::string(problem, span),
                    "timestamp" => Value::string(chrono::Utc::now().to_rfc3339(), span),
                },
                span,
            ));
        });

        // Resolve database
        let database = if let (Some(name), Some(path)) = (db_name, db_path) {
            use couchbase_lite::{Database, DatabaseConfiguration};
            let db_path_obj = std::path::Path::new(&path);
            #[cfg(feature = "enterprise")]
            let encryption_key = _encryption_key
                .as_deref()
                .and_then(|k| EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, k));
            #[cfg(not(feature = "enterprise"))]
            let encryption_key: Option<couchbase_lite::EncryptionKey> = None;
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                encryption_key,
            };
            Database::open(name.as_str(), Some(config))
                .map_err(|e| LabeledError::new(format!("Failed to open database: {}", e)))?
        } else {
            context
                .get_active_database()
                .ok_or_else(|| LabeledError::new("No active database"))?
        };

        let mut replication_collections =
            Self::parse_collections_with_params(&database, &collections_str)?;
        crate::conflict::apply(
            &mut replication_collections,
            conflict.as_ref(),
            engine,
            &conflict_report,
        );

        // Resolve endpoint
        let (
            endpoint,
            endpoint_url,
            auth,
            pinned_cert_data,
            trusted_certs_data,
            accept_self_signed_certs,
        ) = if let Some(url) = target_url {
            let endpoint = Self::create_endpoint(&url, sync_database.clone())
                .map_err(|e| LabeledError::new(format!("Failed to create endpoint: {}", e)))?;
            let url_str = endpoint.url.clone().unwrap_or_default();
            let auth = if let Some(files) = &client_cert {
                if target_username.is_some() || target_password.is_some() {
                    return Err(LabeledError::new(
                        "A client certificate and a password can't be combined",
                    )
                    .with_label("authenticate with one or the other", span));
                }
                Some(files.authenticator(span)?)
            } else if let (Some(u), Some(p)) = (target_username, target_password) {
                Some(couchbase_lite::Authenticator::create_password(&u, &p))
            } else {
                None
            };
            (endpoint, url_str, auth, None, None, accept_self_signed)
        } else {
            let sync_info = if let Some(t) = target_name {
                Self::get_sync_info(context, t.as_str())?
            } else if let Some(t) = admin_target_name {
                Self::get_admin_sync_info(context, t.as_str())?
            } else {
                return Err(LabeledError::new("Failed to find Sync Info").with_label(
                    "Try using a registered sync or endpoint/username/password triplet",
                    span,
                ));
            };
            let endpoint = Self::create_endpoint(&sync_info.endpoint, sync_database)
                .map_err(|e| LabeledError::new(format!("Failed to create endpoint: {}", e)))?;
            let url_str = endpoint.url.clone().unwrap_or_default();
            let auth = Self::create_authenticator(&sync_info);
            let (pc, tc, asc) = Self::load_ssl_certificates(&sync_info)?;
            (endpoint, url_str, auth, pc, tc, asc)
        };

        let config = Self::create_replication_config(
            endpoint,
            &direction_str,
            continuous,
            !auto_purge,
            heartbeat.unwrap_or(300) as u32,
            auth,
            replication_collections,
            pinned_cert_data,
            trusted_certs_data,
            accept_self_signed_certs,
        )?;

        let event_tx_status = event_tx.clone();
        let event_tx_doc = event_tx.clone();
        let span_s = span;

        let status_cb: ReplicatorChangeListener = Box::new(move |status| {
            let activity = match status.activity {
                ReplicatorActivityLevel::Stopped => "stopped",
                ReplicatorActivityLevel::Offline => "offline",
                ReplicatorActivityLevel::Connecting => "connecting",
                ReplicatorActivityLevel::Idle => "idle",
                ReplicatorActivityLevel::Busy => "busy",
            };
            let record = Value::record(
                nu_protocol::record! {
                    "type"              => Value::string("status", span_s),
                    "activity"          => Value::string(activity, span_s),
                    "progress_fraction" => Value::float(status.progress.fraction_complete as f64, span_s),
                    "doc_count"         => Value::int(status.progress.document_count as i64, span_s),
                    "timestamp"         => Value::string(
                        chrono::Utc::now().to_rfc3339(), span_s
                    ),
                },
                span_s,
            );
            let _ = event_tx_status.send(record);
        });

        let doc_cb: ReplicatedDocumentListener = Box::new(move |dir, docs| {
            let dir_str = match dir {
                Direction::Pushed => "pushed",
                Direction::Pulled => "pulled",
            };
            for doc in docs {
                let error_str = doc
                    .error
                    .as_ref()
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default();
                let record = Value::record(
                    nu_protocol::record! {
                        "type"      => Value::string("document", span_s),
                        "doc_id"    => Value::string(doc.id.clone(), span_s),
                        "direction" => Value::string(dir_str, span_s),
                        "flags"     => Value::string(format!("{:?}", doc.flags), span_s),
                        "error"     => Value::string(error_str, span_s),
                        "timestamp" => Value::string(chrono::Utc::now().to_rfc3339(), span_s),
                    },
                    span_s,
                );
                let _ = event_tx_doc.send(record);
            }
        });

        let mut replicator =
            couchbase_lite::Replicator::new(config, Self::create_replication_context())
                .map_err(|e| LabeledError::new(format!("Failed to create replicator: {}", e)))?;
        let mut replicator = replicator.add_change_listener(status_cb);
        let mut replicator = replicator.add_document_listener(doc_cb);
        replicator.start(false);

        // Register in the active replicators registry so `cbl replication stop` works.
        let (cancel_tx, cancel_rx) = mpsc::channel::<()>();
        let replicator_arc = Arc::new(Mutex::new(replicator));
        let id = format!(
            "{}-{}",
            endpoint_url.replace('/', "_"),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        let entry = crate::active_replication::ActiveReplication {
            id: id.clone(),
            target: endpoint_url,
            direction: direction_str,
            collections: collections_str,
            continuous,
            started_at: SystemTime::now(),
            cancel_tx,
            replicator: Arc::clone(&replicator_arc),
            _source_db: None,
            _target_db: None,
        };
        context
            .active_replicators
            .lock()
            .unwrap()
            .insert(id.clone(), entry);

        // Background thread: watches for cancellation and cleans up when done.
        let registry = Arc::clone(&context.active_replicators);
        let id_clone = id.clone();
        let replicator_bg = Arc::clone(&replicator_arc);
        thread::spawn(move || {
            loop {
                if cancel_rx.try_recv().is_ok() {
                    let mut r = replicator_bg.lock().unwrap();
                    let _ = r.stop(Some(10));
                    break;
                }
                let activity = replicator_bg.lock().unwrap().status().activity;
                if !continuous
                    && matches!(
                        activity,
                        ReplicatorActivityLevel::Stopped | ReplicatorActivityLevel::Offline
                    )
                {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
            // Remove from registry first (drops the registry's Arc clone of the replicator).
            // Then drop our Arc clone. Once all Arc refs are gone the replicator is freed,
            // which drops the listener closures holding event_tx_status / event_tx_doc.
            // Only then drop event_tx so the channel disconnects and the ListStream ends.
            registry.lock().unwrap().remove(&id_clone);
            drop(replicator_bg);
            drop(event_tx);
        });

        // Build the ListStream from the channel receiver.
        let signals = engine.signals().clone();
        let stream_iter = std::iter::from_fn(move || {
            loop {
                match event_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(val) => return Some(val),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Check for interrupt between polls.
                        if signals.interrupted() {
                            return None;
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                }
            }
        });

        Ok(PipelineData::ListStream(
            nu_protocol::ListStream::new(stream_iter, span, engine.signals().clone()),
            None,
        ))
    }

    /// Start database-to-database replication with optional parameters
    pub fn start_db_replication_with_params(
        engine: &EngineInterface,
        context: &CblContext,
        target_name: Option<String>,
        direction: String,
        heartbeat: Option<i64>,
        auto_purge: bool,
        continuous: bool,
        collections_str: String,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        target_db_name: Option<String>,
        target_db_path: Option<String>,
        _target_encryption_key: Option<String>,
        field_encryption_key: Option<String>,
        conflict: Option<crate::conflict::ConflictChoice>,
        wait: bool,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        // A closure only runs while this command does, so the command has to wait for the end
        // of the replication, which a continuous one doesn't have.
        if let Some(choice @ crate::conflict::ConflictChoice::Closure(_)) = &conflict {
            if continuous {
                return Err(LabeledError::new("A closure can't resolve conflicts of a continuous replication")
                    .with_label("a continuous replication never ends, so this command could not wait for it; use a strategy name instead", span));
            }
            if !wait {
                choice.require_waiting(
                    "Add --wait to keep the command running until the replication ends",
                    span,
                )?;
            }
        }
        if wait && continuous {
            return Err(LabeledError::new("--wait can't be used with --continuous")
                .with_label("a continuous replication never ends", span));
        }
        let resolver_problems = Arc::new(Mutex::new(Vec::<String>::new()));
        let conflict_report: crate::conflict::ErrorSink = {
            let problems = Arc::clone(&resolver_problems);
            Arc::new(move |problem| problems.lock().unwrap().push(problem))
        };
        // Validate direction
        let direction = Self::validate_direction(&direction)?;

        // Build a human-readable target label before any values are moved.
        // Endpoint::new_with_local_db does not set a URL, so we derive the
        // label from the database name instead.
        let target_label = target_db_name
            .as_deref()
            .or(target_name.as_deref())
            .unwrap_or("local-db")
            .to_string();

        // Determine which source database to use
        let source_database = if let (Some(name), Some(path)) = (db_name, db_path) {
            // Create new database connection with provided parameters
            use couchbase_lite::{Database, DatabaseConfiguration};
            use std::path::Path;

            #[cfg(feature = "enterprise")]
            let encryption_key = if let (Some(key)) = (_encryption_key.clone()) {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {
                None
            };

            let db_path_obj = Path::new(&path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                encryption_key: Default::default(),
            };

            Database::open(name.as_str(), Some(config)).map_err(|e| {
                LabeledError::new("Failed to open source database")
                    .with_label(format!("Database error: {}", e), span)
            })?
        } else {
            // Use context database
            context.get_active_database()
                .ok_or_else(|| LabeledError::new("No active database in context")
                    .with_label("Provide database parameters or use 'cbl-cbm use <database>' to select a database", span))?
        };

        // Determine which target database to use
        let target_database = if let (Some(name), Some(path)) = (target_db_name, target_db_path) {
            // Create new database connection with provided parameters
            use couchbase_lite::{Database, DatabaseConfiguration};
            use std::path::Path;

            #[cfg(feature = "enterprise")]
            let encryption_key = if let (Some(key)) = (_target_encryption_key.clone()) {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {
                None
            };

            let db_path_obj = Path::new(&path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                encryption_key: Default::default(),
            };
            Some(Database::open(name.as_str(), Some(config)).map_err(|e| {
                LabeledError::new("Failed to open target database")
                    .with_label(format!("Database error: {}", e), span)
            })?)
        } else {
            // Use registered target database

            // Get target database info from context
            let target = target_name.expect("There should be a target name");
            let target_db_info = Self::get_database_info(context, &target)?;

            #[cfg(feature = "enterprise")]
            let encryption_key = if let (Some(key)) = (target_db_info.encryption_key.clone()) {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {
                None
            };

            let db_path_obj = Path::new(&target_db_info.path);
            let config = DatabaseConfiguration {
                directory: db_path_obj,
                encryption_key: Default::default(),
            };
            Some(
                Database::open(target_db_info.name.as_str(), Some(config)).map_err(|e| {
                    LabeledError::new("Failed to open target database")
                        .with_label(format!("Database error: {}", e), span)
                })?,
            )
        };

        // Parse collections and create replication collections
        let mut replication_collections =
            Self::parse_collections_with_params(&source_database, &collections_str)?;
        crate::conflict::apply(
            &mut replication_collections,
            conflict.as_ref(),
            engine,
            &conflict_report,
        );

        if replication_collections.is_empty() {
            return Err(LabeledError::new(
                "At least one collection must be specified",
            ));
        }

        // Create target database endpoint for database-to-database replication
        let target_db = target_database.expect("There should be a target database");
        let endpoint = Self::create_database_endpoint(&target_db);

        // Create replicator configuration for database-to-database replication
        // Keep clones alive in the registry so CBL can access them for the
        // replicator's lifetime. The collections hold internal references back
        // to source_database, so it must not be dropped before the replicator.
        let source_db_keep = source_database.clone();
        let target_db_keep = target_db.clone();

        let config = Self::create_db_replication_config(
            source_database,
            endpoint,
            &direction,
            continuous,
            !auto_purge,
            heartbeat.unwrap_or(300) as u32,
            replication_collections,
        )?;

        // Create and start replicator
        let mut replicator = couchbase_lite::Replicator::new(
            config,
            Self::create_replication_context_with_key(field_encryption_key, span)?,
        )
        .map_err(|e| LabeledError::new(format!("Failed to create replicator: {}", e)))?;

        replicator.start(false);

        // Hand off to background thread and return immediately.
        Self::register_and_spawn_with_dbs(
            &target_label,
            &direction,
            replicator,
            &collections_str,
            continuous,
            Arc::clone(&context.active_replicators),
            span,
            Some(source_db_keep),
            Some(target_db_keep),
            wait,
            Some(resolver_problems),
        )
    }

    /// Parse collection string into replication collections with optional scope/collection parameters
    fn parse_collections_with_params(
        database: &couchbase_lite::Database,
        collections_str: &str,
    ) -> Result<Vec<couchbase_lite::ReplicationCollection>, LabeledError> {
        let mut replication_collections = Vec::new();

        if collections_str.trim().is_empty() {
            return Ok(replication_collections);
        }

        // Split by comma to get individual scope.collection pairs
        for collection_pair in collections_str.split(',') {
            let trimmed = collection_pair.trim();
            if trimmed.is_empty() {
                continue;
            }

            // Split by dot to get scope and collection
            let parts: Vec<&str> = trimmed.split('.').collect();
            if parts.len() != 2 {
                return Err(LabeledError::new(format!(
                    "Invalid collection format: '{}'. Expected 'scope.collection'",
                    trimmed
                )));
            }

            let scope = parts[0].trim().to_string();
            let collection = parts[1].trim().to_string();

            // Create collection reference
            let collection_ref = database
                .collection(collection.clone(), scope.clone())
                .map_err(|e| {
                    LabeledError::new(format!("Failed to get collection {}: {}", collection, e))
                })?
                .unwrap();

            // Create ReplicationCollection
            let repl_collection = couchbase_lite::ReplicationCollection {
                collection: collection_ref,
                conflict_resolver: None,
                push_filter: None,
                pull_filter: None,
                channels: couchbase_lite::MutableArray::default(),
                document_ids: couchbase_lite::MutableArray::default(),
            };

            replication_collections.push(repl_collection);
        }

        Ok(replication_collections)
    }

    /// Stop a background replication by ID.
    ///
    /// Sends a cancellation signal to the background thread, which will call
    /// `Replicator::stop` and remove the entry from the registry.
    pub fn stop_replication(
        context: &CblContext,
        replication_id: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let registry = context.active_replicators.lock().unwrap();
        match registry.get(&replication_id) {
            Some(entry) => {
                // Signal the background thread to stop. The thread removes the
                // entry from the registry once the replicator has stopped.
                let _ = entry.cancel_tx.send(());
                drop(registry);
                Ok(SuccessFormatter::simple(
                    &format!("Stop signal sent to replication '{}'", replication_id),
                    span,
                ))
            }
            None => Err(LabeledError::new(format!(
                "No active replication with id '{}'",
                replication_id
            ))),
        }
    }

    /// List all replications currently running on background threads.
    pub fn list_replications(
        context: &CblContext,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let registry = context.active_replicators.lock().unwrap();

        if registry.is_empty() {
            return Ok(SuccessFormatter::simple("No active replications", span));
        }

        let rows: Vec<Value> = registry
            .values()
            .map(|entry| {
                let elapsed = entry
                    .started_at
                    .elapsed()
                    .map(|d| format!("{:.0}s", d.as_secs_f64()))
                    .unwrap_or_else(|_| "?".to_string());

                Value::record(
                    nu_protocol::record! {
                        "id"         => Value::string(entry.id.clone(), span),
                        "target"     => Value::string(entry.target.clone(), span),
                        "direction"  => Value::string(entry.direction.clone(), span),
                        "collections"=> Value::string(entry.collections.clone(), span),
                        "continuous" => Value::bool(entry.continuous, span),
                        "elapsed"    => Value::string(elapsed, span),
                    },
                    span,
                )
            })
            .collect();

        Ok(PipelineData::Value(Value::list(rows, span), None))
    }

    /// Validate replication direction
    fn validate_direction(direction: &str) -> Result<String, LabeledError> {
        match direction.to_lowercase().as_str() {
            "push" | "pull" | "both" => Ok(direction.to_lowercase()),
            _ => Err(LabeledError::new(
                "Invalid direction. Must be 'push', 'pull', or 'both'",
            )),
        }
    }

    /// Get sync information from context
    fn get_sync_info(
        context: &CblContext,
        target_name: &str,
    ) -> Result<crate::sync_info::SyncInfo, LabeledError> {
        let sync_info = context
            .get_registered_public_syncs()
            .get(target_name)
            .cloned();

        match sync_info {
            Some(info) => Ok(info),
            None => Err(LabeledError::new(format!(
                "Sync target '{}' not found in context",
                target_name
            ))),
        }
    }

    /// Get admin sync information from context
    fn get_admin_sync_info(
        context: &CblContext,
        target_name: &str,
    ) -> Result<crate::sync_info::SyncInfo, LabeledError> {
        let sync_info = context
            .get_registered_admin_syncs()
            .get(target_name)
            .cloned();

        match sync_info {
            Some(info) => Ok(info),
            None => Err(LabeledError::new(format!(
                "Sync target '{}' not found in context",
                target_name
            ))),
        }
    }

    /// Get database information from context
    fn get_database_info(
        context: &CblContext,
        target_name: &str,
    ) -> Result<crate::database_info::DatabaseInfo, LabeledError> {
        let db_info = context.registered_databases.get(target_name).cloned();

        match db_info {
            Some(info) => Ok(info),
            None => Err(LabeledError::new(format!(
                "Database target '{}' not found in context",
                target_name
            ))),
        }
    }

    /// Parse collection string into replication collections
    fn parse_collections(
        database: &couchbase_lite::Database,
        collections_str: &str,
        _span: Span,
    ) -> Result<Vec<couchbase_lite::ReplicationCollection>, LabeledError> {
        let mut replication_collections = Vec::new();

        if collections_str.trim().is_empty() {
            return Ok(replication_collections);
        }

        // Split by comma to get individual scope.collection pairs
        for collection_pair in collections_str.split(',') {
            let trimmed = collection_pair.trim();
            if trimmed.is_empty() {
                continue;
            }

            // Split by dot to get scope and collection
            let parts: Vec<&str> = trimmed.split('.').collect();
            if parts.len() != 2 {
                return Err(LabeledError::new(format!(
                    "Invalid collection format: '{}'. Expected 'scope.collection'",
                    trimmed
                )));
            }

            let scope = parts[0].trim().to_string();
            let collection = parts[1].trim().to_string();

            // Create collection reference
            let collection_ref = database
                .collection(collection.clone(), scope.clone())
                .map_err(|e| {
                    LabeledError::new(format!("Failed to get collection {}: {}", collection, e))
                })?
                .unwrap();

            // Create ReplicationCollection
            let repl_collection = couchbase_lite::ReplicationCollection {
                collection: collection_ref,
                conflict_resolver: None,
                push_filter: None,
                pull_filter: None,
                channels: couchbase_lite::MutableArray::default(),
                document_ids: couchbase_lite::MutableArray::default(),
            };

            replication_collections.push(repl_collection);
        }

        Ok(replication_collections)
    }

    /// Create endpoint from URL
    fn create_endpoint(
        url: &str,
        sync_database: String,
    ) -> Result<couchbase_lite::Endpoint, LabeledError> {
        // Validate that this is not a file:// URL which should use database endpoint instead
        if url.starts_with("file://") {
            return Err(LabeledError::new(format!(
                "Invalid URLEndpoint url '{}'. File URLs should use database-to-database replication",
                url
            )));
        }
        let modified_url = if url.starts_with("https://") {
            url.replacen("https://", "wss://", 1)
        } else {
            url.replacen("http://", "ws://", 1)
        };
        let full_url = if sync_database.is_empty() {
            modified_url
        } else {
            format!("{}/{}", modified_url, sync_database)
        };
        couchbase_lite::Endpoint::new_with_url(full_url.as_str())
            .map_err(|e| LabeledError::new(format!("Failed to create endpoint: {}", e)))
    }

    /// Create endpoint from database for database-to-database replication
    fn create_database_endpoint(database: &couchbase_lite::Database) -> couchbase_lite::Endpoint {
        #[cfg(feature = "enterprise")]
        {
            couchbase_lite::Endpoint::new_with_local_db(&database)
        }
        #[cfg(not(feature = "enterprise"))]
        {
            // For community edition, we need to use a different approach
            // This is a placeholder - database-to-database replication may not be supported
            // in the community edition
            panic!("Database-to-database replication requires enterprise edition")
        }
    }

    /// Create authenticator if credentials are available
    fn create_authenticator(
        sync_info: &crate::sync_info::SyncInfo,
    ) -> Option<couchbase_lite::Authenticator> {
        if let (Some(username), Some(password)) = (&sync_info.username, &sync_info.password) {
            Some(couchbase_lite::Authenticator::create_password(
                username, password,
            ))
        } else {
            None
        }
    }

    /// Load certificate from file path
    fn load_certificate(cert_path: &str) -> Result<Vec<u8>, LabeledError> {
        use std::fs;
        use std::path::Path;

        let path = Path::new(cert_path);
        if !path.exists() {
            return Err(LabeledError::new(format!(
                "Certificate file not found: {}",
                cert_path
            )));
        }

        if !path.is_file() {
            return Err(LabeledError::new(format!(
                "Certificate path is not a file: {}",
                cert_path
            )));
        }

        fs::read(path).map_err(|e| {
            LabeledError::new(format!(
                "Failed to read certificate file '{}': {}",
                cert_path, e
            ))
        })
    }

    /// Load SSL certificates from sync info
    fn load_ssl_certificates(
        sync_info: &crate::sync_info::SyncInfo,
    ) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>, bool), LabeledError> {
        // Load pinned certificate if configured
        let pinned_cert = if let Some(cert_path) = &sync_info.pinned_server_certificate {
            Some(Self::load_certificate(cert_path)?)
        } else {
            None
        };

        // Load trusted certificates if configured
        let trusted_certs = if let Some(cert_paths) = &sync_info.trusted_root_certificates {
            let cert_data_list = Self::load_trusted_certificates(cert_paths)?;
            // For now, concatenate all certificates into a single buffer
            // This is a simplified approach - in practice you might want to handle each cert separately
            let total_size: usize = cert_data_list.iter().map(|cert| cert.len()).sum();
            let mut combined_certs = Vec::with_capacity(total_size);
            for cert_data in cert_data_list {
                combined_certs.extend(cert_data);
            }
            Some(combined_certs)
        } else {
            None
        };

        let accept_self_signed = sync_info.accept_self_signed_certificates.unwrap_or(false);

        Ok((pinned_cert, trusted_certs, accept_self_signed))
    }

    /// Load trusted root certificates from file paths
    fn load_trusted_certificates(cert_paths: &[String]) -> Result<Vec<Vec<u8>>, LabeledError> {
        let mut certificates = Vec::new();

        for cert_path in cert_paths {
            let cert_data = Self::load_certificate(cert_path)?;
            certificates.push(cert_data);
        }

        Ok(certificates)
    }

    /// Create replication configuration
    fn create_replication_config(
        endpoint: couchbase_lite::Endpoint,
        direction: &str,
        continuous: bool,
        disable_auto_purge: bool,
        heartbeat: u32,
        auth: Option<couchbase_lite::Authenticator>,
        collections: Vec<couchbase_lite::ReplicationCollection>,
        pinned_server_certificate: Option<Vec<u8>>,
        trusted_root_certificates: Option<Vec<u8>>,
        accept_self_signed_certificates: bool,
    ) -> Result<couchbase_lite::ReplicatorConfiguration, LabeledError> {
        let repl_type = match direction {
            "push" => couchbase_lite::ReplicatorType::Push,
            "pull" => couchbase_lite::ReplicatorType::Pull,
            "both" => couchbase_lite::ReplicatorType::PushAndPull,
            _ => return Err(LabeledError::new("Invalid replication direction")),
        };

        Ok(couchbase_lite::ReplicatorConfiguration {
            database: None,
            endpoint,
            replicator_type: repl_type,
            continuous,
            disable_auto_purge,
            max_attempts: 10,           // Default value
            max_attempt_wait_time: 300, // Default value
            heartbeat,
            authenticator: auth,
            proxy: None,
            headers: std::collections::HashMap::new(),
            pinned_server_certificate: pinned_server_certificate,
            trusted_root_certificates: trusted_root_certificates,
            channels: couchbase_lite::MutableArray::default(),
            document_ids: couchbase_lite::MutableArray::default(),
            accept_parent_domain_cookies: false,
            collections: Some(collections),
            accept_only_self_signed_server_certificate: accept_self_signed_certificates,
        })
    }

    /// Create database-to-database replication configuration
    fn create_db_replication_config(
        source_database: couchbase_lite::Database,
        endpoint: couchbase_lite::Endpoint,
        direction: &str,
        continuous: bool,
        disable_auto_purge: bool,
        heartbeat: u32,
        collections: Vec<couchbase_lite::ReplicationCollection>,
    ) -> Result<couchbase_lite::ReplicatorConfiguration, LabeledError> {
        let repl_type = match direction {
            "push" => couchbase_lite::ReplicatorType::Push,
            "pull" => couchbase_lite::ReplicatorType::Pull,
            "both" => couchbase_lite::ReplicatorType::PushAndPull,
            _ => return Err(LabeledError::new("Invalid replication direction")),
        };

        Ok(couchbase_lite::ReplicatorConfiguration {
            database: None,
            endpoint,
            replicator_type: repl_type,
            continuous,
            disable_auto_purge,
            max_attempts: 10,           // Default value
            max_attempt_wait_time: 300, // Default value
            heartbeat,
            authenticator: None, // No authentication for database-to-database replication
            proxy: None,
            headers: std::collections::HashMap::new(),
            pinned_server_certificate: None,
            trusted_root_certificates: None,
            channels: couchbase_lite::MutableArray::default(),
            document_ids: couchbase_lite::MutableArray::default(),
            accept_parent_domain_cookies: false,
            collections: Some(collections),
            accept_only_self_signed_server_certificate: false,
        })
    }

    /// Create replication configuration context
    fn create_replication_context() -> Box<couchbase_lite::ReplicationConfigurationContext> {
        Box::new(couchbase_lite::ReplicationConfigurationContext {
            push_filter: None,
            pull_filter: None,
            conflict_resolver: None,
            #[cfg(feature = "enterprise")]
            default_collection_property_encryptor: None,
            #[cfg(feature = "enterprise")]
            default_collection_property_decryptor: None,
            #[cfg(feature = "enterprise")]
            collection_property_encryptor: None,
            #[cfg(feature = "enterprise")]
            collection_property_decryptor: None,
            #[cfg(feature = "enterprise")]
            field_encryption_key: None,
            #[cfg(not(feature = "enterprise"))]
            default_collection_property_encryptor: None,
            #[cfg(not(feature = "enterprise"))]
            default_collection_property_decryptor: None,
            #[cfg(not(feature = "enterprise"))]
            collection_property_encryptor: None,
            #[cfg(not(feature = "enterprise"))]
            collection_property_decryptor: None,
            #[cfg(not(feature = "enterprise"))]
            field_encryption_key: None,
        })
    }

    /// Create replication configuration context with an optional AES-256-GCM field encryption key.
    /// The key must be a 64-character hex string (32 bytes).
    fn create_replication_context_with_key(
        field_encryption_key: Option<String>,
        span: Span,
    ) -> Result<Box<couchbase_lite::ReplicationConfigurationContext>, LabeledError> {
        #[cfg(feature = "enterprise")]
        let parsed_key: Option<[u8; 32]> = if let Some(hex) = field_encryption_key {
            if hex.len() != 64 {
                return Err(LabeledError::new("Invalid --field-encryption-key")
                    .with_label("Must be exactly 64 hex characters (32 bytes)", span));
            }
            let bytes = (0..32)
                .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16))
                .collect::<Result<Vec<u8>, _>>()
                .map_err(|_| {
                    LabeledError::new("Invalid --field-encryption-key")
                        .with_label("Contains non-hex characters", span)
                })?;
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            Some(arr)
        } else {
            None
        };

        #[cfg(not(feature = "enterprise"))]
        let _field_encryption_key = field_encryption_key;

        Ok(Box::new(couchbase_lite::ReplicationConfigurationContext {
            push_filter: None,
            pull_filter: None,
            conflict_resolver: None,
            #[cfg(feature = "enterprise")]
            default_collection_property_encryptor: None,
            #[cfg(feature = "enterprise")]
            default_collection_property_decryptor: None,
            #[cfg(feature = "enterprise")]
            collection_property_encryptor: None,
            #[cfg(feature = "enterprise")]
            collection_property_decryptor: None,
            #[cfg(feature = "enterprise")]
            field_encryption_key: parsed_key,
            #[cfg(not(feature = "enterprise"))]
            default_collection_property_encryptor: None,
            #[cfg(not(feature = "enterprise"))]
            default_collection_property_decryptor: None,
            #[cfg(not(feature = "enterprise"))]
            collection_property_encryptor: None,
            #[cfg(not(feature = "enterprise"))]
            collection_property_decryptor: None,
            #[cfg(not(feature = "enterprise"))]
            field_encryption_key: None,
        }))
    }

    /// Start a replicator on a background thread, register it in the registry, and return its ID.
    ///
    /// The caller is responsible for having already called `replicator.start(false)`.
    fn register_and_spawn(
        target_name: &str,
        direction: &str,
        replicator: Replicator,
        collections_str: &str,
        continuous: bool,
        registry: Arc<Mutex<HashMap<String, ActiveReplication>>>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        Self::register_and_spawn_with_dbs(
            target_name,
            direction,
            replicator,
            collections_str,
            continuous,
            registry,
            span,
            None,
            None,
            false,
            None,
        )
    }

    fn register_and_spawn_with_dbs(
        target_name: &str,
        direction: &str,
        replicator: Replicator,
        collections_str: &str,
        continuous: bool,
        registry: Arc<Mutex<HashMap<String, ActiveReplication>>>,
        span: Span,
        source_db: Option<Database>,
        target_db: Option<Database>,
        wait: bool,
        resolver_problems: Option<Arc<Mutex<Vec<String>>>>,
    ) -> Result<PipelineData, LabeledError> {
        let id = format!(
            "{}-{}",
            target_name.replace('/', "_"),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );

        let replicator = Arc::new(Mutex::new(replicator));
        let (cancel_tx, cancel_rx) = mpsc::channel::<()>();

        let entry = ActiveReplication {
            id: id.clone(),
            target: target_name.to_string(),
            direction: direction.to_string(),
            collections: collections_str.to_string(),
            continuous,
            started_at: SystemTime::now(),
            cancel_tx,
            replicator: Arc::clone(&replicator),
            _source_db: source_db,
            _target_db: target_db,
        };

        registry.lock().unwrap().insert(id.clone(), entry);

        let registry_clone = Arc::clone(&registry);
        let id_clone = id.clone();

        let worker = thread::spawn(move || {
            // For non-continuous replications, enforce a deadline so the thread
            // doesn't loop forever while CBL retries a failing connection.
            // 300 s matches CBL's default max_attempt_wait_time but is a hard
            // ceiling regardless of retry state.
            let deadline = if continuous {
                None
            } else {
                Some(std::time::Instant::now() + Duration::from_secs(300))
            };

            loop {
                // Check for cancellation request.
                if cancel_rx.try_recv().is_ok() {
                    let mut r = replicator.lock().unwrap();
                    let _ = r.stop(Some(10));
                    break;
                }

                // Enforce deadline for non-continuous replications.
                if let Some(dl) = deadline {
                    if std::time::Instant::now() >= dl {
                        let mut r = replicator.lock().unwrap();
                        let _ = r.stop(Some(10));
                        break;
                    }
                }

                let activity = replicator.lock().unwrap().status().activity;
                match activity {
                    ReplicatorActivityLevel::Stopped | ReplicatorActivityLevel::Offline => {
                        if !continuous {
                            break;
                        }
                    }
                    _ => {}
                }

                thread::sleep(Duration::from_millis(200));
            }

            registry_clone.lock().unwrap().remove(&id_clone);
        });

        let mut logs = vec![
            nu_protocol::Value::string(
                format!("Replication started for target: {}", target_name),
                span,
            ),
            nu_protocol::Value::string(format!("Direction: {}", direction), span),
            nu_protocol::Value::string(format!("Collections: {}", collections_str), span),
            nu_protocol::Value::string(format!("Replication ID: {}", id), span),
        ];

        if wait {
            // Keep the command (and with it any closure it was given) alive until the
            // replication has ended.
            let _ = worker.join();
            logs.push(nu_protocol::Value::string("Replication finished", span));
            let problems = resolver_problems
                .map(|p| p.lock().unwrap().clone())
                .unwrap_or_default();
            logs.extend(problems.into_iter().map(|p| {
                nu_protocol::Value::string(format!("Conflict resolver problem: {p}"), span)
            }));
        }

        Ok(PipelineData::Value(
            nu_protocol::Value::list(logs, span),
            None,
        ))
    }

    /// Start a `UrlEndpointListener` and stream connection events as a `ListStream`.
    ///
    /// The stream emits:
    ///   - `{type: "started", port, urls}` once the listener is bound
    ///   - `{type: "connection", count, active}` whenever the connection count changes
    ///
    /// The stream ends when the caller interrupts (Ctrl+C).
    #[cfg(feature = "enterprise")]
    pub fn start_listener(
        engine: &EngineInterface,
        context: &CblContext,
        port: u16,
        collections_str: String,
        network_interface: Option<String>,
        read_only: bool,
        enable_delta_sync: bool,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        security: crate::listener_security::ListenerSecurity,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = if let (Some(name), Some(path)) = (db_name, db_path) {
            #[cfg(feature = "enterprise")]
            let encryption_key = _encryption_key
                .as_deref()
                .and_then(|k| EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, k));
            #[cfg(not(feature = "enterprise"))]
            let encryption_key: Option<couchbase_lite::EncryptionKey> = None;
            let config = DatabaseConfiguration {
                directory: std::path::Path::new(&path),
                encryption_key,
            };
            Database::open(name.as_str(), Some(config))
                .map_err(|e| LabeledError::new(format!("Failed to open database: {}", e)))?
        } else {
            context
                .get_active_database()
                .ok_or_else(|| LabeledError::new("No active database in context"))?
        };

        // Resolve collections from the database.
        let collections = Self::parse_collections_with_params(&database, &collections_str)?;
        if collections.is_empty() {
            return Err(LabeledError::new(
                "At least one collection must be specified",
            ));
        }
        // Extract the raw Collection objects (not ReplicationCollection).
        let raw_collections: Vec<couchbase_lite::collection::Collection> =
            collections.into_iter().map(|rc| rc.collection).collect();

        let (tls, authentication, warnings) =
            (security.tls, security.authentication, security.warnings());
        let config = ListenerConfiguration {
            collections: raw_collections,
            port,
            network_interface,
            tls_identity: security.identity,
            authenticator: security.authenticator,
            read_only,
            enable_delta_sync,
        };

        let listener = UrlEndpointListener::new(config)
            .map_err(|e| LabeledError::new(format!("Failed to create listener: {}", e)))?;
        listener
            .start()
            .map_err(|e| LabeledError::new(format!("Failed to start listener: {}", e)))?;

        let bound_port = listener.port();
        let urls = listener.urls();

        let (event_tx, event_rx) = mpsc::sync_channel::<Value>(64);

        // Emit the "started" event immediately.
        let url_vals: Vec<Value> = urls.iter().map(|u| Value::string(u, span)).collect();
        let _ = event_tx.send(Value::record(
            nu_protocol::record! {
                "type" => Value::string("started", span),
                "port" => Value::int(bound_port as i64, span),
                "urls" => Value::list(url_vals, span),
                "tls" => Value::bool(tls, span),
                "authentication" => Value::string(authentication.name(), span),
            },
            span,
        ));
        for warning in warnings {
            let _ = event_tx.send(Value::record(
                nu_protocol::record! {
                    "type" => Value::string("warning", span),
                    "message" => Value::string(warning, span),
                },
                span,
            ));
        }

        // Background thread: polls connection status and emits change events.
        // Exits when the channel receiver is dropped (stream ended / Ctrl+C).
        thread::spawn(move || {
            // Keep the listener alive for the duration of the stream.
            let _listener = listener;
            let mut last_count = 0u64;

            loop {
                let status = _listener.status();
                if status.connection_count != last_count {
                    last_count = status.connection_count;
                    let record = Value::record(
                        nu_protocol::record! {
                            "type"   => Value::string("connection", span),
                            "count"  => Value::int(status.connection_count as i64, span),
                            "active" => Value::int(status.active_connection_count as i64, span),
                        },
                        span,
                    );
                    // If the receiver is gone the stream has ended; exit cleanly.
                    if event_tx.send(record).is_err() {
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(200));
            }

            _listener.stop();
        });

        let signals = engine.signals().clone();
        let stream_iter = std::iter::from_fn(move || {
            loop {
                match event_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(val) => return Some(val),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if signals.interrupted() {
                            return None;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                }
            }
        });

        Ok(PipelineData::ListStream(
            nu_protocol::ListStream::new(stream_iter, span, engine.signals().clone()),
            None,
        ))
    }

    /// Start a `UrlEndpointListener` on a background thread and return its ID.
    ///
    /// Unlike `start_listener`, this does not block the shell. Use
    /// `stop_listener` to tear it down by ID.
    #[cfg(feature = "enterprise")]
    pub fn start_listener_bg(
        context: &CblContext,
        port: u16,
        collections_str: String,
        network_interface: Option<String>,
        read_only: bool,
        enable_delta_sync: bool,
        db_name: Option<String>,
        db_path: Option<String>,
        _encryption_key: Option<String>,
        security: crate::listener_security::ListenerSecurity,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let database = if let (Some(name), Some(path)) = (db_name, db_path) {
            let encryption_key = _encryption_key
                .as_deref()
                .and_then(|k| EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, k));
            let config = DatabaseConfiguration {
                directory: std::path::Path::new(&path),
                encryption_key,
            };
            Database::open(name.as_str(), Some(config))
                .map_err(|e| LabeledError::new(format!("Failed to open database: {}", e)))?
        } else {
            context
                .get_active_database()
                .ok_or_else(|| LabeledError::new("No active database in context"))?
        };

        let collections = Self::parse_collections_with_params(&database, &collections_str)?;
        if collections.is_empty() {
            return Err(LabeledError::new(
                "At least one collection must be specified",
            ));
        }
        let raw_collections: Vec<couchbase_lite::collection::Collection> =
            collections.into_iter().map(|rc| rc.collection).collect();

        let (summary, warnings) = (security.summary(), security.warnings());
        let config = ListenerConfiguration {
            collections: raw_collections,
            port,
            network_interface,
            tls_identity: security.identity,
            authenticator: security.authenticator,
            read_only,
            enable_delta_sync,
        };

        let listener = UrlEndpointListener::new(config)
            .map_err(|e| LabeledError::new(format!("Failed to create listener: {}", e)))?;
        listener
            .start()
            .map_err(|e| LabeledError::new(format!("Failed to start listener: {}", e)))?;

        let bound_port = listener.port();

        let id = format!(
            "listener-{}-{}",
            bound_port,
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );

        let listener = Arc::new(Mutex::new(listener));
        let (cancel_tx, cancel_rx) = mpsc::channel::<()>();

        let entry = crate::active_listener::ActiveListener {
            id: id.clone(),
            port: bound_port,
            collections: collections_str.clone(),
            started_at: SystemTime::now(),
            cancel_tx,
            listener: Arc::clone(&listener),
        };
        context
            .active_listeners
            .lock()
            .unwrap()
            .insert(id.clone(), entry);

        let registry = Arc::clone(&context.active_listeners);
        let id_clone = id.clone();

        thread::spawn(move || {
            loop {
                if cancel_rx.try_recv().is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
            listener.lock().unwrap().stop();
            registry.lock().unwrap().remove(&id_clone);
        });

        // The first line stays "Listener '<id>' started on port <port>"; the rest says how it is
        // secured, and warns about what isn't.
        let mut message = format!("Listener '{}' started on port {}", id, bound_port);
        message.push_str(&format!("\n{summary}"));
        for warning in warnings {
            message.push_str(&format!("\n{warning}"));
        }
        Ok(SuccessFormatter::simple(&message, span))
    }

    /// Stop a background listener by ID.
    #[cfg(feature = "enterprise")]
    pub fn stop_listener(
        context: &CblContext,
        listener_id: String,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let registry = context.active_listeners.lock().unwrap();
        match registry.get(&listener_id) {
            Some(entry) => {
                let _ = entry.cancel_tx.send(());
                drop(registry);
                Ok(SuccessFormatter::simple(
                    &format!("Stop signal sent to listener '{}'", listener_id),
                    span,
                ))
            }
            None => Err(LabeledError::new(format!(
                "No active listener with id '{}'",
                listener_id
            ))),
        }
    }

    /// List all P2P listeners currently running on background threads.
    #[cfg(feature = "enterprise")]
    pub fn list_listeners(context: &CblContext, span: Span) -> Result<PipelineData, LabeledError> {
        let registry = context.active_listeners.lock().unwrap();

        if registry.is_empty() {
            return Ok(SuccessFormatter::simple("No active listeners", span));
        }

        let rows: Vec<Value> = registry
            .values()
            .map(|entry| {
                let elapsed = entry
                    .started_at
                    .elapsed()
                    .map(|d| format!("{:.0}s", d.as_secs_f64()))
                    .unwrap_or_else(|_| "?".to_string());
                let status = entry.listener.lock().unwrap().status();
                Value::record(
                    nu_protocol::record! {
                        "id"          => Value::string(entry.id.clone(), span),
                        "port"        => Value::int(entry.port as i64, span),
                        "collections" => Value::string(entry.collections.clone(), span),
                        "connections" => Value::int(status.connection_count as i64, span),
                        "active"      => Value::int(status.active_connection_count as i64, span),
                        "elapsed"     => Value::string(elapsed, span),
                    },
                    span,
                )
            })
            .collect();

        Ok(PipelineData::Value(Value::list(rows, span), None))
    }

    /// Validate replication target exists
    pub fn validate_replication_target(
        context: &CblContext,
        target_name: &str,
    ) -> Result<(), LabeledError> {
        if !context
            .get_registered_public_syncs()
            .contains_key(target_name)
        {
            return Err(LabeledError::new(format!(
                "Replication target '{}' not found",
                target_name
            )));
        }
        Ok(())
    }

    /// Validate collection format
    pub fn validate_collection_format(collections_str: &str) -> Result<(), LabeledError> {
        if collections_str.trim().is_empty() {
            return Ok(()); // Empty is allowed
        }

        for collection_pair in collections_str.split(',') {
            let trimmed = collection_pair.trim();
            if trimmed.is_empty() {
                continue;
            }

            let parts: Vec<&str> = trimmed.split('.').collect();
            if parts.len() != 2 {
                return Err(LabeledError::new(format!(
                    "Invalid collection format: '{}'. Expected 'scope.collection'",
                    trimmed
                )));
            }

            let scope = parts[0].trim();
            let collection = parts[1].trim();

            if scope.is_empty() || collection.is_empty() {
                return Err(LabeledError::new(format!(
                    "Scope and collection names cannot be empty in '{}'",
                    trimmed
                )));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::read;
    use std::io;

    #[test]
    fn test_validate_direction() {
        assert_eq!(
            ReplicationOperations::validate_direction("push").unwrap(),
            "push"
        );
        assert_eq!(
            ReplicationOperations::validate_direction("PULL").unwrap(),
            "pull"
        );
        assert_eq!(
            ReplicationOperations::validate_direction("Both").unwrap(),
            "both"
        );
        assert!(ReplicationOperations::validate_direction("invalid").is_err());
    }

    #[test]
    fn test_validate_collection_format() {
        assert!(ReplicationOperations::validate_collection_format("").is_ok());
        assert!(ReplicationOperations::validate_collection_format("scope.collection").is_ok());
        assert!(
            ReplicationOperations::validate_collection_format(
                "scope1.collection1,scope2.collection2"
            )
            .is_ok()
        );
        assert!(ReplicationOperations::validate_collection_format("invalid_format").is_err());
        assert!(ReplicationOperations::validate_collection_format("scope.").is_err());
    }
}
