use crate::CouchbaseLitePlugin;
use crate::context::CblContext;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, LabeledError, PipelineData, Signature, Span, SyntaxShape};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct CBMInit;

impl PluginCommand for CBMInit {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbm init"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbm init")
            .named(
                "config-path",
                SyntaxShape::String,
                "Path to a cbm config folder.",
                Some('c'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Initialize the Couchbase Mobile plugin"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let config_path_string = call.get_flag::<String>("config-path")?;
        let config_path = config_path_string.map(PathBuf::from);
        let mut context = plugin.get_context_mut();
        engine.set_gc_disabled(true).map_err(|e| {
            LabeledError::new("Could not disable plugin GC").with_label(e.to_string(), call.head)
        })?;
        let r = initialize_from_config(&mut context, config_path, call.head);

        let left_prompt = engine.get_env_var("PROMPT_COMMAND").unwrap_or(None);
        let right_prompt = engine.get_env_var("PROMPT_COMMAND_RIGHT").unwrap_or(None);
        context.left_prompt = left_prompt;
        context.right_prompt = right_prompt;

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

/// Initialize plugin from configuration
pub fn initialize_from_config(
    context: &mut CblContext,
    config_path: Option<PathBuf>,
    span: Span,
) -> Result<PipelineData, LabeledError> {
    // Attempt to load the vector search extension early so databases that
    // already contain a vector index can be opened without errors.
    #[cfg(feature = "enterprise")]
    let _ = couchbase_lite::enable_vector_search(&crate::context::vector_search_path());

    // Load configuration
    let config = load_config(config_path, span)?;

    // Create databases from config
    let databases = std::collections::HashMap::new();
    *context = make_state(config, databases);
    let active = context.get_active().ok_or_else(|| {
        LabeledError::new("No active database").with_label("the configuration has none", span)
    })?;
    // A fresh config has no registered database (the active name is empty): that is not an error.
    let _ = context.use_database(active.as_str());

    Ok(nu_protocol::PipelineData::Value(
        nu_protocol::Value::nothing(span),
        None,
    ))
}

/// Load configuration from file
fn load_config(
    config_path: Option<PathBuf>,
    span: Span,
) -> Result<Option<crate::config::CBLSHConfig>, LabeledError> {
    // No config file found is not an error, an unusable one is
    crate::config::CBLSHConfig::new(config_path)
        .map_err(|problem| LabeledError::new("Invalid configuration").with_label(problem, span))
}

fn make_state(
    config: Option<crate::config::CBLSHConfig>,
    mut databases: std::collections::HashMap<String, crate::database_info::DatabaseInfo>,
) -> CblContext {
    let mut admin_syncs = std::collections::HashMap::new();
    let mut syncs = std::collections::HashMap::new();
    let (active, _config_location) = if let Some(c) = config {
        let mut active = None;
        for v in c.databases() {
            let name = v.identifier().to_string();
            let path = v.path().clone();
            let encryption_key = v.encryption_key();
            let default_scope = v.default_scope();
            let default_collection = v.default_collection();
            if active.is_none() {
                active = Some(v.identifier().to_owned());
            }
            let database =
                crate::database_info::DatabaseInfo::new(name.clone(), path, encryption_key);
            database.set_active_scope(default_scope);
            database.set_active_collection(default_collection);

            databases.insert(name, database);
        }
        for config in c.syncs() {
            let mut sync = crate::sync_info::SyncInfo::new_with_credentials(
                config.identifier(),
                config.endpoint(),
                config.username(),
                config.password(),
            );

            // Add SSL certificate configuration if present
            if let Some(pinned_cert) = config.pinned_server_certificate() {
                sync = sync.with_pinned_certificate(pinned_cert);
            }

            if let Some(trusted_certs) = config.trusted_root_certificates() {
                sync = sync.with_trusted_certificates(trusted_certs);
            }

            if let Some(accept_self_signed) = config.accept_self_signed_certificates() {
                sync = sync.with_self_signed_acceptance(accept_self_signed);
            }

            if let Some(port) = config.public_port() {
                sync = sync.with_public_port(port);
            }

            syncs.insert(config.identifier(), sync);
        }

        for config in c.admin_syncs() {
            let mut sync = crate::sync_info::SyncInfo::new_with_credentials(
                config.identifier(),
                config.endpoint(),
                config.username(),
                config.password(),
            );

            // Add SSL certificate configuration if present
            if let Some(pinned_cert) = config.pinned_server_certificate() {
                sync = sync.with_pinned_certificate(pinned_cert);
            }

            if let Some(trusted_certs) = config.trusted_root_certificates() {
                sync = sync.with_trusted_certificates(trusted_certs);
            }

            if let Some(port) = config.admin_port() {
                sync = sync.with_admin_port(port);
            }

            if let Some(port) = config.metrics_port() {
                sync = sync.with_metrics_port(port);
            }

            admin_syncs.insert(config.identifier(), sync);
        }

        (active.unwrap_or_default(), c.location().clone())
    } else {
        (String::from("default"), None)
    };

    CblContext::new(
        databases,
        syncs,
        admin_syncs,
        Arc::new(Mutex::new(Some(active))),
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(true)),
        None,
        None,
    )
}
