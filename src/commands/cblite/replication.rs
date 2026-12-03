use crate::CouchbaseLitePlugin;
use crate::ops::replication_ops;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Type};

pub struct CblReplication;

impl PluginCommand for CblReplication {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl replication"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("direction", SyntaxShape::String, "Replication direction: push, pull, or both")
            .required("database", SyntaxShape::String, "The database to sync to.")
            .required("collections", SyntaxShape::String, "List of scope.collection pairs to replicate (e.g., 'scope1.collection1,scope2.collection2')")
            .named("heartbeat", SyntaxShape::Int, "Heartbeat interval in seconds", Some('H'))
            .switch("auto-purge", "Enable auto purge", Some('P'))
            .switch("continuous", "Enable continuous replication", Some('C'))
            .named("name", SyntaxShape::String, "Database name (uses context if not provided)", Some('n'))
            .named("db-path", SyntaxShape::String, "Database path (uses context if not provided)", Some('p'))
            .named("encryption-key", SyntaxShape::String, "Database encryption key (uses context if not provided)", Some('k'))
            .named("target", SyntaxShape::String, "Replication target name from sync context", None)
            .named("admin-target", SyntaxShape::String, "Replication target name from admin sync context", None)
            .named("target-url", SyntaxShape::String, "AppService or Sync Gateway Replication URL", None)
            .named("target-username", SyntaxShape::String, "AppService or Sync Gateway Usename", None)
            .named("target-password", SyntaxShape::String, "AppService or Sync Gateway Password", None)
            .named("pinned-cert", SyntaxShape::String, "Path to pinned server certificate file", None)
            .named("trusted-certs", SyntaxShape::String, "Comma-separated list of trusted root certificate file paths", None)
            .switch("accept-self-signed", "Accept self-signed certificates", None)
            .named("client-cert", SyntaxShape::String, "Client certificate (PEM or DER file) to authenticate with; needs --client-key", None)
            .named("client-key", SyntaxShape::String, "Private key of --client-cert", None)
            .named("client-key-password", SyntaxShape::String, "Password of the client private key", None)
            .named("conflict-resolver", SyntaxShape::OneOf(vec![SyntaxShape::String, SyntaxShape::Closure(None)]), "How to resolve conflicts: local, remote, newest or delete (default: local)", None)
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Manage database replication with specified sync target, direction, and collections"
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                example: "cbl replication both my-db --target mysync --continuous --heartbeat 30 --auto-purge 'myscope:mycollection'",
                description: "Start continuous bidirectional replication with 30s heartbeat and auto-purge enabled",
                result: None,
            },
            Example {
                example: "cbl replication push my-db --target mysync --heartbeat 60 'userscope:users,orderscope:orders'",
                description: "Start push-only replication with 60s heartbeat for multiple collections",
                result: None,
            },
            Example {
                example: "cbl replication pull my-db --target mysync 'default.default'",
                description: "Start pull-only replication for default collection",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let direction = call.req::<String>(0)?;
        let heartbeat = call.get_flag::<i64>("heartbeat")?;
        let auto_purge = call.has_flag("auto-purge")?;
        let continuous = call.has_flag("continuous")?;
        let sync_database = call.req::<String>(1)?;
        let collections_str = call.req::<String>(2)?;

        // Get database optional parameters
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;

        // Get replication optional parameters
        let admin_target_name = call.get_flag::<String>("admin-target")?;
        let target_name = call.get_flag::<String>("target")?;
        let target_url = call.get_flag::<String>("target-url")?;
        let target_username = call.get_flag::<String>("target-username")?;
        let target_password = call.get_flag::<String>("target-password")?;

        // Get SSL certificate parameters
        let pinned_cert = call.get_flag::<String>("pinned-cert")?;
        let trusted_certs_str = call.get_flag::<String>("trusted-certs")?;
        let accept_self_signed = call.has_flag("accept-self-signed")?;
        let conflict =
            crate::conflict::parse_choice(call.get_flag_value("conflict-resolver"), call.head)?;

        // Parse trusted certificates if provided
        let trusted_certs = if let Some(certs_str) = trusted_certs_str {
            Some(
                certs_str
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .collect::<Vec<String>>(),
            )
        } else {
            None
        };

        let context = plugin.get_context();

        // Start replication
        replication_ops::ReplicationOperations::start_replication_with_params(
            &engine,
            &context,
            target_name,
            admin_target_name,
            direction,
            sync_database,
            heartbeat,
            auto_purge,
            continuous,
            collections_str,
            db_name,
            db_path,
            encryption_key,
            target_url,
            target_username,
            target_password,
            pinned_cert,
            trusted_certs,
            accept_self_signed,
            replication_ops::ClientCertFiles::from_call(engine, call)?,
            conflict,
            call.head,
        )
    }
}

pub struct CblReplicationDb;

impl PluginCommand for CblReplicationDb {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl replication-db"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .named("target", SyntaxShape::String, "Target database name from database context", None)
            .required("direction", SyntaxShape::String, "Replication direction: push, pull, or both")
            .named("heartbeat", SyntaxShape::Int, "Heartbeat interval in seconds", Some('H'))
            .switch("auto-purge", "Enable auto purge", Some('P'))
            .switch("continuous", "Enable continuous replication", Some('C'))
            .required("collections", SyntaxShape::String, "List of scope.collection pairs to replicate (e.g., 'scope1.collection1,scope2.collection2')")
            .named("name", SyntaxShape::String, "Source database name (uses context if not provided)", Some('n'))
            .named("db-path", SyntaxShape::String, "Source database path (uses context if not provided)", Some('p'))
            .named("encryption-key", SyntaxShape::String, "Source database encryption key (uses context if not provided)", Some('k'))
            .named("target-name", SyntaxShape::String, "Target database name (alternative to using registered target)", Some('t'))
            .named("target-path", SyntaxShape::String, "Target database path (alternative to using registered target)", Some('T'))
            .named("target-encryption-key", SyntaxShape::String, "Target database encryption key (alternative to using registered target)", Some('K'))
            .named("field-encryption-key", SyntaxShape::String, "64-char hex key for built-in AES-256-GCM field encryption (enterprise only)", None)
            .named("conflict-resolver", SyntaxShape::OneOf(vec![SyntaxShape::String, SyntaxShape::Closure(None)]), "How to resolve conflicts: local, remote, newest or delete (default: local), or a closure {|c| ...} (needs --wait). The closure gets {id, local, remote, local_timestamp, remote_timestamp} and returns \"local\", \"remote\", \"delete\", or a record: the merged document", None)
            .switch("wait", "Keep running until a one-shot replication has finished", None)
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Manage database-to-database replication with specified target database, direction, and collections"
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                example: "cbl replication-db target-db both --continuous --heartbeat 30 --auto-purge 'myscope:mycollection'",
                description: "Start continuous bidirectional replication with registered target database",
                result: None,
            },
            Example {
                example: "cbl replication-db target-db push --heartbeat 60 'userscope:users,orderscope:orders'",
                description: "Start push-only replication with registered target database",
                result: None,
            },
            Example {
                example: "cbl replication-db target-db pull 'default.default' --target-name other-db --target-path /path/to/other/db",
                description: "Start pull-only replication with direct target database parameters",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let direction = call.req::<String>(0)?;
        let heartbeat = call.get_flag::<i64>("heartbeat")?;
        let auto_purge = call.has_flag("auto-purge")?;
        let continuous = call.has_flag("continuous")?;
        let collections_str = call.req::<String>(1)?;

        // Get source database parameters
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;

        // Get target database parameters (alternative to registered target)
        let target_name = call.get_flag::<String>("target")?;

        let target_db_name = call.get_flag::<String>("target-name")?;
        let target_db_path = call.get_flag::<String>("target-path")?;
        let target_encryption_key = call.get_flag::<String>("target-encryption-key")?;
        let field_encryption_key = call.get_flag::<String>("field-encryption-key")?;
        let conflict =
            crate::conflict::parse_choice(call.get_flag_value("conflict-resolver"), call.head)?;

        let context = plugin.get_context();

        replication_ops::ReplicationOperations::start_db_replication_with_params(
            &engine,
            &context,
            target_name,
            direction,
            heartbeat,
            auto_purge,
            continuous,
            collections_str,
            db_name,
            db_path,
            encryption_key,
            target_db_name,
            target_db_path,
            target_encryption_key,
            field_encryption_key,
            conflict,
            call.has_flag("wait")?,
            call.head,
        )
    }
}

pub struct CblReplicationStop;

impl PluginCommand for CblReplicationStop {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl replication stop"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "id",
                SyntaxShape::String,
                "Replication ID returned by cbl replication",
            )
            .input_output_types(vec![(Type::Nothing, Type::Any)])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Stop a background replication by ID"
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            example: "cbl replication stop my-target-1700000000000",
            description: "Stop the replication with the given ID",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let id = call.req::<String>(0)?;
        let context = plugin.get_context();
        replication_ops::ReplicationOperations::stop_replication(&context, id, call.head)
    }
}

pub struct CblReplicationWatch;

impl PluginCommand for CblReplicationWatch {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl replication watch"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "url",
                SyntaxShape::String,
                "Sync Gateway / AppServices endpoint URL",
            )
            .required(
                "collections",
                SyntaxShape::String,
                "Scope.collection pairs to replicate (e.g. _default._default)",
            )
            .named(
                "direction",
                SyntaxShape::String,
                "Replication direction: push, pull, or both (default: both)",
                Some('d'),
            )
            .named(
                "heartbeat",
                SyntaxShape::Int,
                "Heartbeat interval in seconds",
                Some('H'),
            )
            .switch("auto-purge", "Enable auto purge", Some('P'))
            .switch("continuous", "Enable continuous replication", Some('C'))
            .named(
                "name",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('n'),
            )
            .named(
                "db-path",
                SyntaxShape::String,
                "Database path (uses context if not provided)",
                Some('p'),
            )
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key",
                Some('k'),
            )
            .named(
                "target",
                SyntaxShape::String,
                "Replication target name from sync context",
                None,
            )
            .named(
                "admin-target",
                SyntaxShape::String,
                "Replication target name from admin sync context",
                None,
            )
            .named(
                "target-username",
                SyntaxShape::String,
                "Sync Gateway username",
                None,
            )
            .named(
                "target-password",
                SyntaxShape::String,
                "Sync Gateway password",
                None,
            )
            .named(
                "pinned-cert",
                SyntaxShape::String,
                "Path to pinned server certificate",
                None,
            )
            .named(
                "trusted-certs",
                SyntaxShape::String,
                "Comma-separated trusted root certificate paths",
                None,
            )
            .named(
                "client-cert",
                SyntaxShape::String,
                "Client certificate (PEM or DER file) to authenticate with; needs --client-key",
                None,
            )
            .named(
                "client-key",
                SyntaxShape::String,
                "Private key of --client-cert",
                None,
            )
            .named(
                "client-key-password",
                SyntaxShape::String,
                "Password of the client private key",
                None,
            )
            .named(
                "conflict-resolver",
                SyntaxShape::OneOf(vec![SyntaxShape::String, SyntaxShape::Closure(None)]),
                "How to resolve conflicts: local, remote, newest or delete (default: local)",
                None,
            )
            .switch(
                "accept-self-signed",
                "Accept self-signed certificates",
                None,
            )
            .input_output_types(vec![(Type::Nothing, Type::List(Box::new(Type::Any)))])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Start a replication and stream document and status events as a list"
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            example: "cbl replication watch https://my.sg.host/db _default._default --continuous | first 10",
            description: "Stream the first 10 replication events from a Sync Gateway endpoint",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let target_url_pos = call.req::<String>(0)?;
        let collections_str = call.req::<String>(1)?;
        let direction = call
            .get_flag::<String>("direction")?
            .unwrap_or_else(|| "both".to_string());
        // positional URL goes to target_url; sync_database is unused for URL-based replication
        let sync_database = String::new();
        let heartbeat = call.get_flag::<i64>("heartbeat")?;
        let auto_purge = call.has_flag("auto-purge")?;
        let continuous = call.has_flag("continuous")?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let target_name = call.get_flag::<String>("target")?;
        let admin_target = call.get_flag::<String>("admin-target")?;
        // Positional URL takes precedence; --target-url is no longer in the signature
        let target_url = Some(target_url_pos);
        let target_username = call.get_flag::<String>("target-username")?;
        let target_password = call.get_flag::<String>("target-password")?;
        let pinned_cert = call.get_flag::<String>("pinned-cert")?;
        let trusted_certs_str = call.get_flag::<String>("trusted-certs")?;
        let accept_self_signed = call.has_flag("accept-self-signed")?;
        let conflict =
            crate::conflict::parse_choice(call.get_flag_value("conflict-resolver"), call.head)?;

        let trusted_certs = trusted_certs_str.map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .collect::<Vec<_>>()
        });

        let context = plugin.get_context();

        replication_ops::ReplicationOperations::watch_replication(
            engine,
            &context,
            target_name,
            admin_target,
            direction,
            sync_database,
            heartbeat,
            auto_purge,
            continuous,
            collections_str,
            db_name,
            db_path,
            encryption_key,
            target_url,
            target_username,
            target_password,
            pinned_cert,
            trusted_certs,
            accept_self_signed,
            replication_ops::ClientCertFiles::from_call(engine, call)?,
            conflict,
            call.head,
        )
    }
}

#[cfg(feature = "enterprise")]
pub struct CblReplicationListen;

#[cfg(feature = "enterprise")]
impl PluginCommand for CblReplicationListen {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl listener start"
    }

    fn signature(&self) -> Signature {
        crate::listener_security::add_flags(
            Signature::build(self.name())
                .required(
                    "port",
                    SyntaxShape::Int,
                    "Port to listen on (0 = OS-assigned)",
                )
                .required(
                    "collections",
                    SyntaxShape::String,
                    "Scope.collection pairs to expose (e.g. _default._default)",
                )
                .named(
                    "network-interface",
                    SyntaxShape::String,
                    "Network interface or IP to bind to (default: all)",
                    Some('i'),
                )
                .switch(
                    "read-only",
                    "Allow pull from peers only (no push)",
                    Some('r'),
                )
                .switch("delta-sync", "Enable delta sync", Some('d'))
                .named(
                    "name",
                    SyntaxShape::String,
                    "Database name (uses context if not provided)",
                    Some('n'),
                )
                .named(
                    "db-path",
                    SyntaxShape::String,
                    "Database path (uses context if not provided)",
                    Some('p'),
                )
                .named(
                    "encryption-key",
                    SyntaxShape::String,
                    "Database encryption key",
                    Some('k'),
                )
                .input_output_types(vec![(Type::Nothing, Type::List(Box::new(Type::Any)))])
                .category(Category::Database),
        )
    }

    fn description(&self) -> &str {
        "Start a P2P listener and stream connection events (enterprise only)"
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                example: "cbl listener start 4984 _default._default",
                description: "Listen on port 4984 and stream connection events",
                result: None,
            },
            Example {
                example: "cbl listener start 0 _default._default | each { |e| print $e }",
                description: "Listen on an OS-assigned port and print each event",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let port = call.req::<i64>(0)? as u16;
        let collections_str = call.req::<String>(1)?;
        let network_interface = call.get_flag::<String>("network-interface")?;
        let read_only = call.has_flag("read-only")?;
        let enable_delta_sync = call.has_flag("delta-sync")?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let security = crate::listener_security::ListenerSecurityOptions::from_call(engine, call)?
            .build(call.head)?;

        let context = plugin.get_context();

        replication_ops::ReplicationOperations::start_listener(
            engine,
            &context,
            port,
            collections_str,
            network_interface,
            read_only,
            enable_delta_sync,
            db_name,
            db_path,
            encryption_key,
            security,
            call.head,
        )
    }
}

#[cfg(feature = "enterprise")]
pub struct CblReplicationListenBg;

#[cfg(feature = "enterprise")]
impl PluginCommand for CblReplicationListenBg {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl listener start-bg"
    }

    fn signature(&self) -> Signature {
        crate::listener_security::add_flags(
            Signature::build(self.name())
                .required(
                    "port",
                    SyntaxShape::Int,
                    "Port to listen on (0 = OS-assigned)",
                )
                .required(
                    "collections",
                    SyntaxShape::String,
                    "Scope.collection pairs to expose (e.g. _default._default)",
                )
                .named(
                    "network-interface",
                    SyntaxShape::String,
                    "Network interface or IP to bind to (default: all)",
                    Some('i'),
                )
                .switch(
                    "read-only",
                    "Allow pull from peers only (no push)",
                    Some('r'),
                )
                .switch("delta-sync", "Enable delta sync", Some('d'))
                .named(
                    "name",
                    SyntaxShape::String,
                    "Database name (uses context if not provided)",
                    Some('n'),
                )
                .named(
                    "db-path",
                    SyntaxShape::String,
                    "Database path (uses context if not provided)",
                    Some('p'),
                )
                .named(
                    "encryption-key",
                    SyntaxShape::String,
                    "Database encryption key",
                    Some('k'),
                )
                .input_output_types(vec![(Type::Nothing, Type::Any)])
                .category(Category::Database),
        )
    }

    fn description(&self) -> &str {
        "Start a background P2P listener and return its ID (enterprise only)"
    }

    fn examples(&self) -> Vec<Example> {
        vec![
            Example {
                example: "cbl listener start-bg 4984 _default._default",
                description: "Start a background listener on port 4984 and return its ID",
                result: None,
            },
            Example {
                example: "let id = cbl listener start-bg 0 _default._default",
                description: "Start on an OS-assigned port; use the returned ID to stop it later",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let port = call.req::<i64>(0)? as u16;
        let collections_str = call.req::<String>(1)?;
        let network_interface = call.get_flag::<String>("network-interface")?;
        let read_only = call.has_flag("read-only")?;
        let enable_delta_sync = call.has_flag("delta-sync")?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let security = crate::listener_security::ListenerSecurityOptions::from_call(engine, call)?
            .build(call.head)?;

        let context = plugin.get_context();

        replication_ops::ReplicationOperations::start_listener_bg(
            &context,
            port,
            collections_str,
            network_interface,
            read_only,
            enable_delta_sync,
            db_name,
            db_path,
            encryption_key,
            security,
            call.head,
        )
    }
}

#[cfg(feature = "enterprise")]
pub struct CblReplicationListenStop;

#[cfg(feature = "enterprise")]
impl PluginCommand for CblReplicationListenStop {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl listener stop"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "id",
                SyntaxShape::String,
                "Listener ID returned by cbl replication listen-bg",
            )
            .input_output_types(vec![(Type::Nothing, Type::Any)])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Stop a background P2P listener by ID (enterprise only)"
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            example: "cbl listener stop listener-4984-1700000000000",
            description: "Stop the listener with the given ID",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let id = call.req::<String>(0)?;
        let context = plugin.get_context();
        replication_ops::ReplicationOperations::stop_listener(&context, id, call.head)
    }
}

#[cfg(feature = "enterprise")]
pub struct CblReplicationListenList;

#[cfg(feature = "enterprise")]
impl PluginCommand for CblReplicationListenList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl listener list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .input_output_types(vec![(Type::Nothing, Type::Any)])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "List all background P2P listeners (enterprise only)"
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            example: "cbl listener list",
            description: "Show all active background listeners with their port, collections, and connection counts",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.get_context();
        replication_ops::ReplicationOperations::list_listeners(&context, call.head)
    }
}

pub struct CblReplicationList;

impl PluginCommand for CblReplicationList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl replication list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .input_output_types(vec![(Type::Nothing, Type::Any)])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "List all replications currently running in the background"
    }

    fn examples(&self) -> Vec<Example> {
        vec![Example {
            example: "cbl replication list",
            description: "Show all active background replications",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.get_context();
        replication_ops::ReplicationOperations::list_replications(&context, call.head)
    }
}
