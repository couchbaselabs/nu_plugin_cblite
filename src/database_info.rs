use crate::sync_ext::LockExt;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Debug, Serialize, Deserialize)]
pub struct DatabaseInfo {
    pub name: String,
    pub path: String,
    pub encryption_key: Option<String>,
    pub(crate) active_scope: Mutex<Option<String>>,
    pub(crate) active_collection: Mutex<Option<String>>,
}

impl Clone for DatabaseInfo {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            path: self.path.clone(),
            encryption_key: self.encryption_key.clone(),
            active_scope: Mutex::new(self.active_scope.lock_or_recover().clone()),
            active_collection: Mutex::new(self.active_collection.lock_or_recover().clone()),
        }
    }
}

impl DatabaseInfo {
    pub fn new(name: String, path: String, encryption_key: Option<String>) -> Self {
        Self {
            name,
            path,
            encryption_key,
            active_scope: Mutex::new(None),
            active_collection: Mutex::new(None),
        }
    }

    pub fn get_active_scope(&self) -> Option<String> {
        self.active_scope.lock_or_recover().clone()
    }

    pub fn get_active_collection(&self) -> Option<String> {
        self.active_collection.lock_or_recover().clone()
    }

    pub fn set_active_scope(&self, scope: Option<String>) {
        *self.active_scope.lock_or_recover() = scope;
    }

    pub fn set_active_collection(&self, collection: Option<String>) {
        *self.active_collection.lock_or_recover() = collection;
    }
}
