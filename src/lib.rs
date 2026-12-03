// Lints silenced on purpose, so that `cargo clippy -- -D warnings` can gate CI:
// - too_many_arguments, result_large_err, type_complexity: the ops layer mirrors the command flags
//   one to one, and LabeledError is large by design (nushell's type).
// - ambiguous_glob_reexports: the Sync Gateway / App Services modules are generated from OpenAPI
//   specs, and several specs define the same command names.
// - dead_code: a number of helpers in ops/ are not called yet (listed by `cargo clippy` without this
//   line); delete them or wire them up before removing the allow.
#![allow(
    clippy::too_many_arguments,
    clippy::result_large_err,
    clippy::type_complexity,
    ambiguous_glob_reexports,
    dead_code
)]
// Without the `enterprise` feature, code that only the enterprise build uses (encryption keys, the
// vector-search extension path) looks unused.
#![cfg_attr(
    not(feature = "enterprise"),
    allow(unused_imports, unused_variables, clippy::unnecessary_lazy_evaluations)
)]

#[cfg(feature = "enterprise")]
pub mod active_listener;
pub mod active_replication;
pub mod commands;
mod config;
mod conflict;
mod context;
mod database_info;
#[cfg(feature = "enterprise")]
mod embedder;
pub(crate) mod fleece_nu;
#[cfg(feature = "enterprise")]
mod listener_security;
#[cfg(feature = "enterprise")]
mod model_io;
mod ops;
mod paths;
pub mod sync_ext;
mod sync_info;

use crate::commands::*;
use crate::context::CblContext;
use crate::sync_ext::LockExt;
// Plugin operation modules
use nu_plugin::Plugin;
use std::collections::HashMap;
use std::env;
use std::sync::{Arc, Mutex, MutexGuard};

pub struct CouchbaseLitePlugin {
    pub(crate) context: Arc<Mutex<CblContext>>,
}

impl Plugin for CouchbaseLitePlugin {
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    fn commands(&self) -> Vec<Box<dyn nu_plugin::PluginCommand<Plugin = Self>>> {
        let apps_public_commands = crate::commands::appservices::public::all_commands();
        let apps_admin_commands = crate::commands::appservices::admin::all_commands();
        let apps_metric_commands = crate::commands::appservices::metrics::all_commands();

        let sg_public_commands = crate::commands::sg::public::all_commands();
        let sg_admin_commands = crate::commands::sg::admin::all_commands();
        let sg_metric_commands = crate::commands::sg::metrics::all_commands();

        let mut commands: Vec<Box<dyn nu_plugin::PluginCommand<Plugin = Self>>> = vec![
            Box::new(CbmEnv),
            Box::new(CbmEnvRegisterCBL),
            Box::new(CbmEnvUnregisterCBL),
            Box::new(CbmEnvList),
            Box::new(CbmEnvUseCBL),
            Box::new(CbmEnvUseSync),
            Box::new(CbmEnvScopeCBL),
            Box::new(CbmEnvCollectionCBL),
            Box::new(CblEnvCollectionCreate),
            Box::new(CblEnvCollectionDelete),
            Box::new(CblEnvMaintenance),
            Box::new(CblDocGet),
            Box::new(CblDocUpsert),
            Box::new(CblDocRemove),
            Box::new(CblDocs),
            Box::new(CblDocExist),
            Box::new(CblDocInsert),
            Box::new(CblDocImport),
            Box::new(CblDocRemoveExpiration),
            Box::new(CblDocGetExpiration),
            Box::new(CblDocSetExpiration),
            Box::new(CblQuery),
            Box::new(CblIndexCreate),
            Box::new(CblIndexCreateArray),
            Box::new(CblIndexList),
            Box::new(CblIndexGet),
            Box::new(CblIndexDelete),
            Box::new(CBMClose),
            Box::new(CBMInit),
            Box::new(CBMStatus),
            Box::new(CblReplication),
            Box::new(CblReplicationWatch),
            Box::new(CblReplicationStop),
            Box::new(CblReplicationList),
            Box::new(CBLBlobInfo),
            Box::new(CBLCreateBlob),
            Box::new(CBLDeleteBlob),
            Box::new(CBLBlobSaveStandalone),
            Box::new(CBLBlobGetStandalone),
            Box::new(CBLBlobDeleteStandalone),
            Box::new(CBLDatabaseCopy),
            Box::new(CBLDatabaseDelete),
            Box::new(CBLDatabaseExists),
            Box::new(CBLScope),
            Box::new(CBLCollection),
            Box::new(CblVectorSearch),
            Box::new(CblVectorIndexCreate),
            Box::new(CblVectorIndexPending),
            Box::new(CblVectorIndexUpdate),
            Box::new(CblVectorIndexList),
            Box::new(CblVectorIndexDelete),
            Box::new(CblSchemaExport),
            Box::new(CblSchemaImport),
            Box::new(CblFtsIndexCreate),
            Box::new(CblFtsIndexList),
            Box::new(CblFtsIndexDelete),
            Box::new(CblFtsSearch),
            Box::new(CblPredictionRegister),
            Box::new(CblPredictionUnregister),
            #[cfg(feature = "enterprise")]
            Box::new(CblPredictionRun),
            #[cfg(feature = "enterprise")]
            Box::new(CblModelInfo),
            #[cfg(feature = "enterprise")]
            Box::new(CblEmbedderRegister),
            #[cfg(feature = "enterprise")]
            Box::new(CblEmbedderList),
            #[cfg(feature = "enterprise")]
            Box::new(CblEmbedderUnregister),
            #[cfg(feature = "enterprise")]
            Box::new(CblEmbed),
            #[cfg(feature = "enterprise")]
            Box::new(CblReplicationDb),
            #[cfg(feature = "enterprise")]
            Box::new(CblReplicationListen),
            #[cfg(feature = "enterprise")]
            Box::new(CblReplicationListenBg),
            #[cfg(feature = "enterprise")]
            Box::new(CblReplicationListenStop),
            #[cfg(feature = "enterprise")]
            Box::new(CblReplicationListenList),
            Box::new(StreamChars),
            Box::new(PauseStream),
            Box::new(ResumeStream),
        ];

        commands.extend(apps_public_commands);
        commands.extend(apps_admin_commands);
        commands.extend(apps_metric_commands);

        commands.extend(sg_public_commands);
        commands.extend(sg_admin_commands);
        commands.extend(sg_metric_commands);

        // Every command runs from the directory the user is in
        commands
            .into_iter()
            .map(|c| {
                Box::new(crate::paths::InUserDir(c))
                    as Box<dyn nu_plugin::PluginCommand<Plugin = Self>>
            })
            .collect()
    }
}

impl CouchbaseLitePlugin {
    pub fn new() -> Self {
        Self {
            context: Arc::new(Mutex::new(CblContext::new(
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(false)),
                None,
                None,
            ))),
        }
    }

    pub fn get_context(&self) -> MutexGuard<'_, CblContext> {
        self.context.lock_or_recover()
    }

    pub fn get_context_mut(&self) -> MutexGuard<'_, CblContext> {
        self.context.lock_or_recover()
    }

    pub fn get_plugin_status(&self) -> bool {
        let context = self.get_context();
        context.initialized()
    }
}

impl Default for CouchbaseLitePlugin {
    fn default() -> Self {
        Self::new()
    }
}
