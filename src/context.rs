use crate::active_replication::ActiveReplication;
#[cfg(feature = "enterprise")]
use crate::active_listener::ActiveListener;
use crate::database_info::DatabaseInfo;
use crate::sync_info::SyncInfo;
use couchbase_lite::{Database, DatabaseConfiguration, EncryptionAlgorithm, EncryptionKey};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use nu_plugin::EngineInterface;
use nu_protocol::{Span, Value};

unsafe impl Send for CblContext {}
// unsafe impl Sync for CblContext {}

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
        right_prompt: Option<Value>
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
        let _ = engine.add_env_var("PROMPT_COMMAND_RIGHT", self.right_prompt.as_ref().unwrap_or(&Value::string(String::new(), span)).clone());
    }

    pub fn set_prompt(&self, engine: &EngineInterface, span: Span) {
        if let Some(left) = self.left_prompt.as_ref() {
            let _ = engine.add_env_var("PROMPT_COMMAND", left.clone());
        }
        let _ = engine.add_env_var("PROMPT_COMMAND_RIGHT", self.right_prompt.as_ref().unwrap_or(&Value::string(String::new(), span)).clone());
    }

    pub fn get_prompt(&self, _span: Span) -> String {
        let (db_name, scope_name, collection_name, sync_name) = self.get_prompt_data();
        format!("🛢️ {} in 🗄  {}.{} 🖧 {}", db_name, scope_name, collection_name, sync_name)
    }

    pub fn set_context_prompt(&self, engine: &EngineInterface, span: Span, prompt: String) {
        let _ = engine.add_env_var("PROMPT_COMMAND",  nu_protocol::Value::string(prompt, span));
        let _ = engine.add_env_var("PROMPT_COMMAND_RIGHT", nu_protocol::Value::string(String::new(), span));
    }

    pub fn get_prompt_data(&self) -> (String, String, String, String) {
        let db_name = self.get_active().unwrap_or_else(|| "?".to_string());
        let sync = self.get_active_sync().unwrap_or_else(|| "?".to_string());

        let (scope_name, collection_name) = if let Some(active_db_name) = &self.get_active() {
            if let Some(db_info) = self.get_registered_databases().get(active_db_name) {
                // Extract the values while holding the context lock
                let scope_name = db_info.active_scope.lock().unwrap().as_ref().cloned().unwrap_or_else(|| "_default".to_string());
                let collection_name = db_info.active_collection.lock().unwrap().as_ref().cloned().unwrap_or_else(|| "_default".to_string());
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
        let prompt = format!("🛢️ {} in 🗄  {}.{}  🖧 {}\n ", db_name, scope_name, collection_name, sync_name);
        prompt
    }

    pub fn unregister_database(&mut self, name: &str) -> bool {
        if let Some(current) = &*self.active.lock().unwrap() {
            if current == name {
                let mut active_guard = self.active.lock().unwrap();
                *active_guard = None;

                let active_db_clone = self.active_database.clone();
                let mut active_db_guard = active_db_clone.lock().unwrap();
                if let Some(db) = active_db_guard.take() {
                    let _ = db.close();
                }
                *active_db_guard = None;
            }
        }
        self.registered_databases.remove(name).is_some()
    }

    pub fn use_database(&mut self, name: &str) -> Result<(), String> {
        if let Some(db_info) = self.registered_databases.get(name) {
            // Close current database if open
            let active_db_clone = self.active_database.clone();
            let mut activeguard = active_db_clone.lock().unwrap();
            if let Some(db) = activeguard.take() {
                let _ = db.close();
            }
            drop(activeguard);

            let db_path = Path::new(&db_info.path);

            // Load vector search extension before opening so databases that
            // already contain a vector index don't fail on the SQLite module.
            #[cfg(feature = "enterprise")]
            let _ = couchbase_lite::enable_vector_search("/usr/local/lib");

            #[cfg(feature = "enterprise")]
            let encryption_key = if let (Some(key)) = (db_info.encryption_key.clone()) {
                EncryptionKey::new_from_password(EncryptionAlgorithm::AES256, key.as_str())
            } else {None};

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
                    let mut activeguard = active_db_clone.lock().unwrap();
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

        if let Some(db) = &*self.active.lock().unwrap() {
            context.insert("database".to_string(), db.clone());
        }

        // Get current scope and collection from the active database's info
        if let Some(active_db_name) = &*self.active.lock().unwrap() {
            if let Some(db_info) = self.registered_databases.get(active_db_name) {
                if let Some(scope) = &*db_info.active_scope.lock().unwrap() {
                    context.insert("scope".to_string(), scope.clone());
                }
                if let Some(collection) = &*db_info.active_collection.lock().unwrap() {
                    context.insert("collection".to_string(), collection.clone());
                }
            }
        }

        if let Some(sync) = &*self.active_sync.lock().unwrap() {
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
        if let Some(active_db_name) = &*self.active.lock().unwrap() {
            if let Some(db_info) = self.registered_databases.get_mut(active_db_name) {
                *db_info.active_scope.lock().unwrap() = Some(scope);
                // Reset collection when changing scope
                *db_info.active_collection.lock().unwrap() = None;
            }
        }
    }

    pub fn set_collection(&mut self, collection: String) {
        if let Some(active_db_name) = &*self.active.lock().unwrap() {
            if let Some(db_info) = self.registered_databases.get_mut(active_db_name) {
                *db_info.active_collection.lock().unwrap() = Some(collection);
            }
        }
    }

    pub fn get_full_collection_path(&self) -> Option<String> {
        if let Some(active_db_name) = &*self.active.lock().unwrap() {
            if let Some(db_info) = self.registered_databases.get(active_db_name) {
                if let (Some(scope), Some(collection)) = (
                    &*db_info.active_scope.lock().unwrap(),
                    &*db_info.active_collection.lock().unwrap()
                ) {
                    return Some(format!("{}.{}", scope, collection));
                }
            }
        }
        None
    }

    pub fn get_active_database(&self) -> Option<Database> {
        let active_db_clone = self.active_database.clone();
        let active_guard = active_db_clone.lock().unwrap();
        active_guard.clone()
    }

    pub fn set_initialized(&self, initialized: bool) {
        let mut init = self.initialized.lock().unwrap();
        *init = initialized;
    }
    pub fn initialized(&self) -> bool{
        self.initialized.lock().unwrap().clone()
    }

    pub fn get_registered_databases(&self) -> &HashMap<String, DatabaseInfo> {
        &self.registered_databases
    }
    
    pub fn get_active(&self) -> Option<String> {
        self.active.lock().unwrap().clone()
    }

    pub fn get_active_sync(&self) -> Option<String> {
        self.active_sync.lock().unwrap().clone()
    }

    pub fn register_database(&mut self, name: String, db_info: DatabaseInfo) {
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
        if let Some(current_sync) = &*self.active_sync.lock().unwrap() {
            if current_sync == name {
                if self.registered_public_syncs.contains_key(name) {
                    let mut active_sync_guard = self.active_sync.lock().unwrap();
                    *active_sync_guard = None;
                }
            }
        }
        self.registered_public_syncs.remove(name).is_some()
    }

    pub fn unregister_admin_sync(&mut self, name: &str) -> bool {
        if let Some(current_sync) = &*self.active_sync.lock().unwrap() {
            if current_sync == name {
                if self.registered_admin_syncs.contains_key(name) {
                    let mut active_sync_guard = self.active_sync.lock().unwrap();
                    *active_sync_guard = None;
                }
            }
        }
        self.registered_admin_syncs.remove(name).is_some()
    }

    pub fn use_sync(&mut self, name: &str) -> Result<(), String> {
        if self.registered_admin_syncs.contains_key(name) || self.registered_public_syncs.contains_key(name) {
            self.active_sync = Arc::new(Mutex::new(Some(name.to_string())));
            Ok(())
        } else {
            Err(format!("Sync '{}' not registered", name))
        }
    }

}
