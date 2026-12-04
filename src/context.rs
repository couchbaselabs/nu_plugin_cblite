#[cfg(feature = "enterprise")]
use crate::active_listener::ActiveListener;
use crate::active_replication::ActiveReplication;
use crate::database_info::DatabaseInfo;
use crate::sync_ext::LockExt;
use crate::sync_info::SyncInfo;
use couchbase_lite::{Database, DatabaseConfiguration, EncryptionAlgorithm, EncryptionKey};
use nu_plugin::EngineInterface;
use nu_protocol::{Span, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Directory of the Couchbase Lite Vector Search extension: `CBLITE_VECTOR_SEARCH_PATH`, else the
/// default install location. The extension must be enabled before a database is opened, so this is
/// read when the plugin initialises, not only when an index is created.
#[cfg(feature = "enterprise")]
pub fn vector_search_path() -> String {
    std::env::var("CBLITE_VECTOR_SEARCH_PATH")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "/usr/local/lib".to_string())
}
pub struct CblContext {
    pub registered_databases: HashMap<String, DatabaseInfo>,
    pub registered_public_syncs: HashMap<String, SyncInfo>,
    pub registered_admin_syncs: HashMap<String, SyncInfo>,
    pub active: Arc<Mutex<Option<String>>>,
    pub active_sync: Arc<Mutex<Option<String>>>,
    pub active_database: Arc<Mutex<Option<Database>>>,
    pub initialized: Arc<Mutex<bool>>,
    pub left_prompt: Option<Value>,
    pub right_prompt: Option<Value>,
    pub paused: Arc<Mutex<bool>>,
    /// Registry of replications running on background threads.
    pub active_replicators: Arc<Mutex<HashMap<String, ActiveReplication>>>,
    /// Registry of P2P listeners running on background threads.
    #[cfg(feature = "enterprise")]
    pub active_listeners: Arc<Mutex<HashMap<String, ActiveListener>>>,
}

impl CblContext {
    pub fn new(
        databases: HashMap<String, DatabaseInfo>,
        public_syncs: HashMap<String, SyncInfo>,
        admin_syncs: HashMap<String, SyncInfo>,
        active: Arc<Mutex<Option<String>>>,
        active_sync: Arc<Mutex<Option<String>>>,
        active_database: Arc<Mutex<Option<Database>>>,
        initialized: Arc<Mutex<bool>>,
        left_prompt: Option<Value>,
        right_prompt: Option<Value>,
    ) -> Self {
        Self {
            registered_databases: databases,
            registered_public_syncs: public_syncs,
            registered_admin_syncs: admin_syncs,
            active,
            active_sync,
            active_database,
            initialized,
            left_prompt,
            right_prompt,
            paused: Arc::new(Mutex::new(false)),
            active_replicators: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(feature = "enterprise")]
            active_listeners: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn recover_prompt(&self, engine: &EngineInterface, span: Span) {
        if let Some(left) = self.left_prompt.as_ref() {
            let _ = engine.add_env_var("PROMPT_COMMAND", left.clone());
        }
        let _ = engine.add_env_var(
            "PROMPT_COMMAND_RIGHT",
            self.right_prompt
                .as_ref()
                .unwrap_or(&Value::string(String::new(), span))
                .clone(),
        );
    }

    pub fn set_prompt(&self, engine: &EngineInterface, span: Span) {
        if let Some(left) = self.left_prompt.as_ref() {
            let _ = engine.add_env_var("PROMPT_COMMAND", left.clone());
        }
        let _ = engine.add_env_var(
            "PROMPT_COMMAND_RIGHT",
            self.right_prompt
                .as_ref()
                .unwrap_or(&Value::string(String::new(), span))
                .clone(),
        );
    }

    pub fn get_prompt(&self, _span: Span) -> String {
        let (db_name, scope_name, collection_name, sync_name) = self.get_prompt_data();
        format!(
            "🛢️ {} in 🗄  {}.{} 🖧 {}",
            db_name, scope_name, collection_name, sync_name
        )
    }

    pub fn set_context_prompt(&self, engine: &EngineInterface, span: Span, prompt: String) {
        let _ = engine.add_env_var("PROMPT_COMMAND", nu_protocol::Value::string(prompt, span));
        let _ = engine.add_env_var(
            "PROMPT_COMMAND_RIGHT",
            nu_protocol::Value::string(String::new(), span),
        );
    }

    pub fn get_prompt_data(&self) -> (String, String, String, String) {
        let db_name = self.get_active().unwrap_or_else(|| "?".to_string());
        let sync = self.get_active_sync().unwrap_or_else(|| "?".to_string());

        let (scope_name, collection_name) = if let Some(active_db_name) = &self.get_active() {
            if let Some(db_info) = self.get_registered_databases().get(active_db_name) {
                // Extract the values while holding the context lock
                let scope_name = db_info
                    .active_scope
                    .lock_or_recover()
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(|| "_default".to_string());
                let collection_name = db_info
                    .active_collection
                    .lock_or_recover()
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(|| "_default".to_string());
                (scope_name, collection_name)
            } else {
                ("_default".to_string(), "_default".to_string())
            }
        } else {
            ("_default".to_string(), "_default".to_string())
        };

        (db_name, scope_name, collection_name, sync)
    }

    pub fn build_prompt(&self, _engine: &EngineInterface, _span: Span) -> String {
        let (db_name, scope_name, collection_name, sync_name) = self.get_prompt_data();
        let prompt = format!(
            "🛢️ {} in 🗄  {}.{}  🖧 {}\n ",
            db_name, scope_name, collection_name, sync_name
        );
        prompt
    }

    pub fn unregister_database(&mut self, name: &str) -> bool {
        if let Some(current) = &*self.active.lock_or_recover()
            && current == name
        {
            let mut active_guard = self.active.lock_or_recover();
            *active_guard = None;

            let active_db_clone = self.active_database.clone();
            let mut active_db_guard = active_db_clone.lock_or_recover();
            if let Some(db) = active_db_guard.take() {
                let _ = db.close();
            }
            *active_db_guard = None;
        }
        self.registered_databases.remove(name).is_some()
    }

    /// Drops the plugin's handle on the active database (if any) and clears the active name,
    /// returning the name that was active.
    ///
    /// Couchbase Lite only closes a database when its last handle goes away, refuses to delete one
    /// that is still open, and Windows won't remove the files of an open database either. So the
    /// plugin has to let go of it when it is closed or before the database is deleted; holding on
    /// to it keeps the files open for as long as the plugin runs (and, on platforms that allow
    /// deleting open files, leaves a handle on deleted files).
    pub fn release_active_database(&mut self) -> Option<String> {
        let name = self.active.lock_or_recover().take();
        self.active_database.lock_or_recover().take();
        name
    }

    /// Releases the active database if it is the database `name` stored in `directory`, so that it
    /// can be deleted. Returns whether it was released.
    pub fn release_database(&mut self, name: &str, directory: &Path) -> bool {
        if self.active.lock_or_recover().as_deref() != Some(name) {
            return false;
        }
        let same_place = self
            .registered_databases
            .get(name)
            .is_none_or(|info| same_directory(Path::new(&info.path), directory));
        same_place && self.release_active_database().is_some()
    }

    pub fn use_database(&mut self, name: &str) -> Result<(), String> {
        if let Some(db_info) = self.registered_databases.get(name) {
            // Close current database if open
            let active_db_clone = self.active_database.clone();
            let mut activeguard = active_db_clone.lock_or_recover();
            if let Some(db) = activeguard.take() {
                let _ = db.close();
            }
            drop(activeguard);

            let db_path = Path::new(&db_info.path);

            // Load vector search extension before opening so databases that
            // already contain a vector index don't fail on the SQLite module.
            #[cfg(feature = "enterprise")]
            let _ = couchbase_lite::enable_vector_search(&crate::context::vector_search_path());

            #[cfg(feature = "enterprise")]
            let encryption_key = if let Some(key) = db_info.encryption_key.clone() {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {
                None
            };

            let config = DatabaseConfiguration {
                directory: db_path,
                #[cfg(feature = "enterprise")]
                encryption_key,
                #[cfg(not(feature = "enterprise"))]
                encryption_key: None,
            };
            match Database::open(name, Some(config)) {
                Ok(database) => {
                    let active_db_clone = self.active_database.clone();
                    let mut activeguard = active_db_clone.lock_or_recover();
                    *activeguard = Some(database);
                    self.active = Arc::new(Mutex::new(Some(name.to_string())));
                    Ok(())
                }
                Err(e) => Err(format!("Failed to open database: {}", e)),
            }
        } else {
            Err(format!("Database '{}' not registered", name))
        }
    }

    pub fn get_current_context(&self) -> HashMap<String, String> {
        let mut context = HashMap::new();

        if let Some(db) = &*self.active.lock_or_recover() {
            context.insert("database".to_string(), db.clone());
        }

        // Get current scope and collection from the active database's info
        if let Some(active_db_name) = &*self.active.lock_or_recover()
            && let Some(db_info) = self.registered_databases.get(active_db_name)
        {
            if let Some(scope) = &*db_info.active_scope.lock_or_recover() {
                context.insert("scope".to_string(), scope.clone());
            }
            if let Some(collection) = &*db_info.active_collection.lock_or_recover() {
                context.insert("collection".to_string(), collection.clone());
            }
        }

        if let Some(sync) = &*self.active_sync.lock_or_recover() {
            context.insert("sync".to_string(), sync.clone());
            if self.registered_public_syncs.contains_key(sync) {
                context.insert("sync_type".to_string(), "public".to_string());
            } else if self.registered_admin_syncs.contains_key(sync) {
                context.insert("sync_type".to_string(), "admin".to_string());
            }
        }
        context
    }

    pub fn set_scope(&mut self, scope: String) {
        if let Some(active_db_name) = &*self.active.lock_or_recover()
            && let Some(db_info) = self.registered_databases.get_mut(active_db_name)
        {
            *db_info.active_scope.lock_or_recover() = Some(scope);
            // Reset collection when changing scope
            *db_info.active_collection.lock_or_recover() = None;
        }
    }

    pub fn set_collection(&mut self, collection: String) {
        if let Some(active_db_name) = &*self.active.lock_or_recover()
            && let Some(db_info) = self.registered_databases.get_mut(active_db_name)
        {
            *db_info.active_collection.lock_or_recover() = Some(collection);
        }
    }

    pub fn get_full_collection_path(&self) -> Option<String> {
        if let Some(active_db_name) = &*self.active.lock_or_recover()
            && let Some(db_info) = self.registered_databases.get(active_db_name)
            && let (Some(scope), Some(collection)) = (
                &*db_info.active_scope.lock_or_recover(),
                &*db_info.active_collection.lock_or_recover(),
            )
        {
            return Some(format!("{}.{}", scope, collection));
        }
        None
    }

    pub fn get_active_database(&self) -> Option<Database> {
        let active_db_clone = self.active_database.clone();
        let active_guard = active_db_clone.lock_or_recover();
        active_guard.clone()
    }

    pub fn set_initialized(&self, initialized: bool) {
        let mut init = self.initialized.lock_or_recover();
        *init = initialized;
    }
    pub fn initialized(&self) -> bool {
        *self.initialized.lock_or_recover()
    }

    pub fn get_registered_databases(&self) -> &HashMap<String, DatabaseInfo> {
        &self.registered_databases
    }

    pub fn get_active(&self) -> Option<String> {
        self.active.lock_or_recover().clone()
    }

    pub fn get_active_sync(&self) -> Option<String> {
        self.active_sync.lock_or_recover().clone()
    }

    pub fn register_database(&mut self, name: String, mut db_info: DatabaseInfo) {
        // Registered for later: it must not depend on the directory the user is in then
        db_info.path = crate::paths::absolute(&db_info.path);
        self.registered_databases.insert(name, db_info);
    }

    pub fn get_registered_public_syncs(&self) -> &HashMap<String, SyncInfo> {
        &self.registered_public_syncs
    }

    pub fn get_registered_admin_syncs(&self) -> &HashMap<String, SyncInfo> {
        &self.registered_admin_syncs
    }

    pub fn register_public_sync(&mut self, name: String, sync_info: SyncInfo) {
        self.registered_public_syncs.insert(name, sync_info);
    }

    pub fn register_admin_sync(&mut self, name: String, sync_info: SyncInfo) {
        self.registered_admin_syncs.insert(name, sync_info);
    }

    pub fn unregister_public_sync(&mut self, name: &str) -> bool {
        if let Some(current_sync) = &*self.active_sync.lock_or_recover()
            && current_sync == name
            && self.registered_public_syncs.contains_key(name)
        {
            let mut active_sync_guard = self.active_sync.lock_or_recover();
            *active_sync_guard = None;
        }
        self.registered_public_syncs.remove(name).is_some()
    }

    pub fn unregister_admin_sync(&mut self, name: &str) -> bool {
        if let Some(current_sync) = &*self.active_sync.lock_or_recover()
            && current_sync == name
            && self.registered_admin_syncs.contains_key(name)
        {
            let mut active_sync_guard = self.active_sync.lock_or_recover();
            *active_sync_guard = None;
        }
        self.registered_admin_syncs.remove(name).is_some()
    }

    pub fn use_sync(&mut self, name: &str) -> Result<(), String> {
        if self.registered_admin_syncs.contains_key(name)
            || self.registered_public_syncs.contains_key(name)
        {
            self.active_sync = Arc::new(Mutex::new(Some(name.to_string())));
            Ok(())
        } else {
            Err(format!("Sync '{}' not registered", name))
        }
    }
}

/// Whether two paths name the same directory (compared canonically when they exist).
fn same_directory(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database_info::DatabaseInfo;

    fn new_context() -> CblContext {
        CblContext::new(
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(false)),
            None,
            None,
        )
    }

    /// A context with a database `name` registered in `dir` and made the active one, as
    /// `cbm-env register` followed by `cbm-env use` does.
    fn context_using(name: &str, dir: &Path) -> CblContext {
        let mut context = new_context();
        context.register_database(
            name.to_string(),
            DatabaseInfo::new(name.to_string(), dir.to_string_lossy().to_string(), None),
        );
        context.use_database(name).expect("use database");
        context
    }

    // The plugin's `cbl db delete` used to remove the files while the active database was still
    // open: Windows refuses ("file in use"), and elsewhere it leaves the plugin holding a handle
    // on deleted files.
    #[test]
    fn an_active_database_must_be_released_before_it_can_be_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = context_using("mem", dir.path());
        assert_eq!(context.get_active().as_deref(), Some("mem"));
        assert!(Database::exists("mem", dir.path()));

        // While the plugin holds it, the database can't be deleted (Windows can't remove the files)
        if cfg!(windows) {
            assert!(
                Database::delete_file("mem", dir.path()).is_err(),
                "an open database must not be deletable"
            );
        }

        assert!(context.release_database("mem", dir.path()));
        assert!(context.get_active().is_none());
        assert!(context.get_active_database().is_none());

        assert!(Database::delete_file("mem", dir.path()).is_ok());
        assert!(!Database::exists("mem", dir.path()));
    }

    #[test]
    fn release_database_only_releases_the_matching_active_database() {
        let dir = tempfile::tempdir().unwrap();
        let other_dir = tempfile::tempdir().unwrap();
        let mut context = context_using("mem", dir.path());

        // Another name, or the same name in another directory, is left alone
        assert!(!context.release_database("other", dir.path()));
        assert!(!context.release_database("mem", other_dir.path()));
        assert_eq!(context.get_active().as_deref(), Some("mem"));
        assert!(context.get_active_database().is_some());

        assert!(context.release_database("mem", dir.path()));
        // Nothing active any more: releasing again does nothing
        assert!(!context.release_database("mem", dir.path()));
        assert!(context.release_active_database().is_none());
    }

    #[test]
    fn releasing_the_active_database_closes_it_when_nothing_else_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut context = context_using("mem", dir.path());

        // A command in flight holds its own handle (a clone): the database stays usable for it
        let in_flight = context.get_active_database().expect("active database");
        assert_eq!(context.release_active_database().as_deref(), Some("mem"));
        assert!(in_flight.default_collection().is_ok());

        // ...and deleting is only possible once that handle is gone as well
        drop(in_flight);
        assert!(Database::delete_file("mem", dir.path()).is_ok());
    }
}
