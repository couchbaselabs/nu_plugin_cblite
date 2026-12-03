use crate::CouchbaseLitePlugin;
use crate::commands::utils;
use crate::context::CblContext;
use crate::ops::context_ops;
use crate::ops::database_ops;
use crate::ops::operations::SuccessFormatter;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, Span, SyntaxShape};

pub struct CbmEnv;

impl PluginCommand for CbmEnv {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name()).category(Category::Database)
    }

    fn description(&self) -> &str {
        "Show current Couchbase Mobile context"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env",
            description: "Show current Couchbase Mobile context",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.get_context();
        context_ops::ContextOperations::show_current_context(&context, call.head)
    }
}

pub struct CbmEnvRegisterCBL;

impl PluginCommand for CbmEnvRegisterCBL {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env register cbl"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Database name")
            .required("path", SyntaxShape::String, "Database file path")
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key",
                Some('K'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Register a Couchbase Lite database"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env register cbl mydb /path/to/database.cblite2",
            description: "Register a database with name 'mydb'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name = call.req::<String>(0)?;
        let path = call.req::<String>(1)?;

        let current_dir = engine.get_current_dir()?;
        let db_path = utils::rename_file_path(Some(path.as_str()), &current_dir)?;
        let parent_db_path = db_path.parent();
        match parent_db_path {
            Some(path) => {
                if !path.exists() {
                    return Ok(PipelineData::Value(
                        nu_protocol::Value::string(
                            format!("Database parent folder '{}' not found", path.display()),
                            call.head,
                        ),
                        None,
                    ));
                }
            }
            None => {
                return Ok(PipelineData::Value(
                    nu_protocol::Value::string("Database parent folder not found", call.head),
                    None,
                ));
            }
        }

        let path_str = db_path.to_string_lossy().to_string();

        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let mut context = plugin.get_context_mut();
        let r = database_ops::DatabaseOperations::register_database(
            &mut context,
            name,
            path_str,
            encryption_key,
            call.head,
        );

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CbmEnvUnregisterCBL;

impl PluginCommand for CbmEnvUnregisterCBL {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl-env unregister cbl"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Database name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Unregister a Couchbase Lite database"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl-env unregister cbl mydb",
            description: "Unregister database 'mydb'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name = call.req::<String>(0)?;
        let mut context = plugin.get_context_mut();
        let r =
            database_ops::DatabaseOperations::unregister_database(&mut context, name, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CbmEnvList;

impl PluginCommand for CbmEnvList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name()).category(Category::Database)
    }

    fn description(&self) -> &str {
        "List registered Couchbase Lite databases, Sync Gateways and Capella AppServices"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env list",
            description: "List all registered databases",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let context = plugin.get_context();
        database_ops::DatabaseOperations::list_databases(&context, call.head)
    }
}

pub struct CbmEnvUseCBL;

impl PluginCommand for CbmEnvUseCBL {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env use cbl"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Database name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Use a registered Couchbase Lite database"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl-cbm use cbl mydb",
            description: "Switch to database 'mydb'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name = call.req::<String>(0)?;
        let mut context = plugin.get_context_mut();
        let r = use_database(&mut context, name, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CbmEnvScopeCBL;

impl PluginCommand for CbmEnvScopeCBL {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env scope"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Scope name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Set current scope context"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env scope _default",
            description: "Set current scope to '_default'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let scope = call.req::<String>(0)?;
        let mut context = plugin.get_context_mut();
        let r = context_ops::ContextOperations::set_scope_context(&mut context, scope, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CbmEnvCollectionCBL;

impl PluginCommand for CbmEnvCollectionCBL {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env collection"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Collection name")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Set current collection context"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env collection _default",
            description: "Set current collection to '_default'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let collection = call.req::<String>(0)?;
        let mut context = plugin.get_context_mut();
        let r = context_ops::ContextOperations::set_collection_context(
            &mut context,
            collection,
            call.head,
        );

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}

pub struct CbmEnvUseSync;

impl PluginCommand for CbmEnvUseSync {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbm-env use sync"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Sync identifier")
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Use a registered sync"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbm-env use sync travel-sample",
            description: "Switch to sync 'travel-sample'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let name = call.req::<String>(0)?;
        let mut context = plugin.get_context_mut();
        let r = use_sync(&mut context, name, call.head);

        let prompt = context.build_prompt(engine, call.head);
        context.set_context_prompt(engine, call.head, prompt);
        r
    }
}
fn build_sync_info(
    plugin: &CouchbaseLitePlugin,
    call: &EvaluatedCall,
) -> Result<(String, String, String), LabeledError> {
    let (url, username, password) = if let Some(sync_name) = call.get_flag::<String>("sync")? {
        // Use registered sync
        let context = plugin.get_context();
        let syncs = context.get_registered_admin_syncs();

        let sync_info = syncs
            .get(&sync_name)
            .ok_or_else(|| LabeledError::new(format!("Sync '{}' not found", sync_name)))?;

        let endpoint = sync_info.endpoint.clone();
        let (user, pass) = sync_info.credentials().ok_or_else(|| {
            LabeledError::new(format!("Sync '{}' missing credentials", sync_name))
        })?;

        (endpoint, user.to_string(), pass.to_string())
    } else if let Some(url) = call.get_flag::<String>("endpoint")? {
        // Use direct parameters
        let username = call.get_flag::<String>("username")?.ok_or_else(|| {
            LabeledError::new("Username is required when using direct connection")
        })?;
        let password = call.get_flag::<String>("password")?.ok_or_else(|| {
            LabeledError::new("Password is required when using direct connection")
        })?;

        (url, username, password)
    } else if let Some(sync_name) = plugin.get_context().get_active_sync() {
        // Use registered sync
        let context = plugin.get_context();
        let syncs = context.get_registered_admin_syncs();

        let sync_info = syncs
            .get(&sync_name)
            .ok_or_else(|| LabeledError::new(format!("Sync '{}' not found", sync_name)))?;

        let endpoint = sync_info.endpoint.clone();
        let (user, pass) = sync_info.credentials().ok_or_else(|| {
            LabeledError::new(format!("Sync '{}' missing credentials", sync_name))
        })?;

        (endpoint, user.to_string(), pass.to_string())
    } else {
        return Err(LabeledError::new(
            "No sync found, you should either pass a sync name, an endpoint/username/password triplet or have an active sync in context.",
        ));
    };
    Ok((url, username, password))
}

/// Switch to a different database
pub fn use_database(
    context: &mut CblContext,
    name: String,
    span: Span,
) -> Result<PipelineData, LabeledError> {
    match context.use_database(&name) {
        Ok(()) => Ok(SuccessFormatter::simple(
            &format!("Now using database '{}'", name),
            span,
        )),
        Err(e) => Err(LabeledError::new("Failed to use database").with_label(e, span)),
    }
}

/// Switch to a different sync
pub fn use_sync(
    context: &mut CblContext,
    name: String,
    span: Span,
) -> Result<PipelineData, LabeledError> {
    match context.use_sync(&name) {
        Ok(()) => Ok(SuccessFormatter::simple(
            &format!("Now using sync '{}'", name),
            span,
        )),
        Err(e) => Err(LabeledError::new("Failed to use new sync").with_label(e, span)),
    }
}
