use log::debug;
use log::error;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;
use std::path::PathBuf;
use std::{fmt, fs};
use toml::ser::Error;

/// Holds the complete config in an aggregated manner.
#[derive(Debug, Deserialize, Serialize)]
pub struct CBLSHConfig {
    version: usize,

    /// Stores the path from which it got loaded, if present
    #[serde(skip)]
    path: Option<PathBuf>,

    #[serde(alias = "cblite", default)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    databases: Vec<CBLiteConfig>,

    #[serde(alias = "sync", default)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    syncs: Vec<SyncConfig>,

    #[serde(alias = "async", default)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    admin_syncs: Vec<SyncConfig>,
}

impl CBLSHConfig {
    /// Tries to load the configuration from different paths.
    ///
    /// It first tries the `.cbm/config` in the current directory, and if not found there
    /// it then tries the home directory (so `~/.cbm/config`).
    ///
    /// `Ok(None)` means there is no config file; a file that can't be read as a config is an
    /// error that says which file and why.
    pub fn new(config_path: Option<PathBuf>) -> Result<Option<Self>, String> {
        let (mut config, standalone_credentials) = if let Some(p) = config_path {
            let Some(config) = try_config_from_path(p.clone())? else {
                return Ok(None);
            };

            let standalone_credentials = try_credentials_from_path(p)?;

            (config, standalone_credentials)
        } else {
            let dirs: Vec<PathBuf> = [std::env::current_dir().ok(), dirs::home_dir()]
                .into_iter()
                .flatten()
                .collect();
            let Some(config) = first_found(&dirs, try_config_from_dot_path)? else {
                return Ok(None);
            };

            let standalone_credentials = first_found(&dirs, try_credentials_from_dot_path)?;
            (config, standalone_credentials)
        };

        if let Some(standalone) = standalone_credentials {
            for sync in config.syncs_mut() {
                let identifier = sync.identifier().to_owned();
                let config_credentials = sync.credentials_mut();

                for cred in &standalone.syncs {
                    if cred.identifier() == identifier {
                        if config_credentials.username.is_none() && cred.username.is_some() {
                            config_credentials.username.clone_from(&cred.username)
                        }
                        if config_credentials.password.is_none() && cred.password.is_some() {
                            config_credentials.password.clone_from(&cred.password)
                        }
                    }
                }
            }
            for sync in config.admin_syncs_mut() {
                let identifier = sync.identifier().to_owned();
                let config_credentials = sync.credentials_mut();

                for cred in &standalone.syncs {
                    if cred.identifier() == identifier {
                        if config_credentials.username.is_none() && cred.username.is_some() {
                            config_credentials.username.clone_from(&cred.username)
                        }
                        if config_credentials.password.is_none() && cred.password.is_some() {
                            config_credentials.password.clone_from(&cred.password)
                        }
                    }
                }
            }
        }

        Ok(Some(config))
    }

    pub fn location(&self) -> &Option<PathBuf> {
        &self.path
    }

    /// Builds the config from a raw input string.
    pub fn from_str(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }

    pub fn to_str(&self) -> Result<String, Error> {
        toml::to_string(self)
    }

    /// Returns the individual configurations for all the clusters configured.
    pub fn databases(&self) -> &Vec<CBLiteConfig> {
        &self.databases
    }

    pub fn databases_mut(&mut self) -> &mut Vec<CBLiteConfig> {
        &mut self.databases
    }

    pub fn syncs(&self) -> &Vec<SyncConfig> {
        &self.syncs
    }

    pub fn syncs_mut(&mut self) -> &mut Vec<SyncConfig> {
        &mut self.syncs
    }
    pub fn admin_syncs(&self) -> &Vec<SyncConfig> {
        &self.admin_syncs
    }

    pub fn admin_syncs_mut(&mut self) -> &mut Vec<SyncConfig> {
        &mut self.admin_syncs
    }
}

impl Default for CBLSHConfig {
    fn default() -> Self {
        Self {
            databases: vec![],
            version: 1,
            path: None,
            syncs: vec![],
            admin_syncs: vec![],
        }
    }
}

/// The first directory of `dirs` in which `find` finds something; an error stops the search.
fn first_found<T>(
    dirs: &[PathBuf],
    find: fn(PathBuf) -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    for dir in dirs {
        if let Some(found) = find(dir.clone())? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn try_config_from_dot_path(mut path: PathBuf) -> Result<Option<CBLSHConfig>, String> {
    path.push(".cbm");
    try_config_from_path(path)
}

/// `Ok(None)`: there is no `config` file in `path`. An error: there is one, but it is unusable.
fn try_config_from_path(mut path: PathBuf) -> Result<Option<CBLSHConfig>, String> {
    path.push("config");

    match fs::read_to_string(&path) {
        Ok(r) => {
            let mut conf = CBLSHConfig::from_str(&r)
                .map_err(|e| format!("Failed to parse the config file {}: {e}", path.display()))?;
            conf.path = Some(path);
            Ok(Some(conf))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            debug!("Could not locate {:?} because of {:?}", path, e);
            Ok(None)
        }
        Err(e) => Err(format!(
            "Failed to read the config file {}: {e}",
            path.display()
        )),
    }
}

fn try_credentials_from_dot_path(mut path: PathBuf) -> Result<Option<CredentialsFromFile>, String> {
    path.push(".cbm");
    try_credentials_from_path(path)
}

fn try_credentials_from_path(mut path: PathBuf) -> Result<Option<CredentialsFromFile>, String> {
    path.push("credentials");

    match fs::read_to_string(&path) {
        Ok(r) => CredentialsFromFile::from_str(&r).map(Some).map_err(|e| {
            format!(
                "Failed to parse the credentials file {}: {e}",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            debug!("Could not locate {:?} because of {:?}", path, e);
            Ok(None)
        }
        Err(e) => Err(format!(
            "Failed to read the credentials file {}: {e}",
            path.display()
        )),
    }
}

#[derive(Deserialize, Serialize)]
pub struct SyncConfig {
    identifier: String,
    endpoint: String,
    #[serde(flatten)]
    credentials: CBLiteCredentials,
    #[serde(rename(
        deserialize = "pinned-server-certificate",
        serialize = "pinned-server-certificate"
    ))]
    pinned_server_certificate: Option<String>,
    #[serde(rename(
        deserialize = "trusted-root-certificates",
        serialize = "trusted-root-certificates"
    ))]
    trusted_root_certificates: Option<Vec<String>>,
    #[serde(rename(
        deserialize = "accept-self-signed-certificates",
        serialize = "accept-self-signed-certificates"
    ))]
    accept_self_signed_certificates: Option<bool>,
    #[serde(rename(deserialize = "public-port", serialize = "public-port"))]
    public_port: Option<i32>,
    #[serde(rename(deserialize = "admin-port", serialize = "admin-port"))]
    admin_port: Option<i32>,
    #[serde(rename(deserialize = "metrics-port", serialize = "metrics-port"))]
    metrics_port: Option<i32>,
}

impl SyncConfig {
    pub fn identifier(&self) -> String {
        self.identifier.clone()
    }

    pub fn endpoint(&self) -> String {
        self.endpoint.clone()
    }

    pub fn credentials_mut(&mut self) -> &mut CBLiteCredentials {
        &mut self.credentials
    }

    pub fn username(&self) -> String {
        if let Some(u) = &self.credentials.username {
            return u.clone();
        }
        error!(
            "No username found in config or credentials file for identifier \"{}\"!",
            self.identifier
        );
        std::process::exit(-1);
    }
    pub fn password(&self) -> String {
        if let Some(p) = &self.credentials.password {
            return p.clone();
        }
        error!(
            "No password found in config or credentials file for identifier \"{}\"!",
            self.identifier
        );
        std::process::exit(-1);
    }

    pub fn pinned_server_certificate(&self) -> Option<String> {
        self.pinned_server_certificate.clone()
    }

    pub fn trusted_root_certificates(&self) -> Option<Vec<String>> {
        self.trusted_root_certificates.clone()
    }

    pub fn accept_self_signed_certificates(&self) -> Option<bool> {
        self.accept_self_signed_certificates
    }

    pub fn public_port(&self) -> Option<i32> {
        self.public_port
    }
    pub fn metrics_port(&self) -> Option<i32> {
        self.metrics_port
    }
    pub fn admin_port(&self) -> Option<i32> {
        self.admin_port
    }
}

impl Debug for SyncConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncConfig")
            .field("identifier", &self.identifier)
            .field("endpoint", &self.endpoint)
            .field("username", &"****")
            .field("password", &"****")
            .finish()
    }
}

#[derive(Debug)]
pub struct CBLiteConfigBuilder {
    identifier: String,
    path: String,
    default_scope: Option<String>,
    default_collection: Option<String>,
    display_name: Option<String>,
    encryption_key: Option<String>,
}

impl CBLiteConfigBuilder {
    pub fn new(identifier: impl Into<String>, path: impl Into<String>) -> CBLiteConfigBuilder {
        Self {
            identifier: identifier.into(),
            path: path.into(),
            default_scope: None,
            default_collection: None,
            display_name: None,
            encryption_key: None,
        }
    }

    pub fn default_scope(mut self, scope: impl Into<Option<String>>) -> CBLiteConfigBuilder {
        self.default_scope = scope.into();
        self
    }

    pub fn default_collection(
        mut self,
        collection: impl Into<Option<String>>,
    ) -> CBLiteConfigBuilder {
        self.default_collection = collection.into();
        self
    }

    pub fn encryption_key(
        mut self,
        encryption_key: impl Into<Option<String>>,
    ) -> CBLiteConfigBuilder {
        self.encryption_key = encryption_key.into();
        self
    }

    pub fn build(self) -> CBLiteConfig {
        CBLiteConfig {
            identifier: self.identifier,
            path: self.path,
            default_scope: self.default_scope,
            default_collection: self.default_collection,
            display_name: self.display_name,
            encryption_key: self.encryption_key,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CBLiteConfig {
    identifier: String,
    path: String,
    #[serde(rename(deserialize = "encryption-key", serialize = "encryption-key"))]
    encryption_key: Option<String>,
    #[serde(rename(deserialize = "default-scope", serialize = "default-scope"))]
    default_scope: Option<String>,
    #[serde(rename(deserialize = "default-collection", serialize = "default-collection"))]
    default_collection: Option<String>,
    #[serde(rename(deserialize = "user-display-name", serialize = "user-display-name"))]
    display_name: Option<String>,
}

impl CBLiteConfig {
    pub fn identifier(&self) -> &str {
        self.identifier.as_ref()
    }
    pub fn path(&self) -> &String {
        &self.path
    }
    pub fn encryption_key(&self) -> Option<String> {
        self.encryption_key.as_ref().cloned()
    }
    pub fn default_scope(&self) -> Option<String> {
        self.default_scope.as_ref().cloned()
    }
    pub fn default_collection(&self) -> Option<String> {
        self.default_collection.as_ref().cloned()
    }
    pub fn display_name(&self) -> Option<String> {
        self.display_name.clone()
    }
}

#[derive(Deserialize, Serialize)]
pub struct CBLiteCredentials {
    username: Option<String>,
    password: Option<String>,
}

impl Debug for CBLiteCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClusterCredentials")
            .field("username", &self.username)
            .field(
                "password",
                &self.password.clone().map(|_| "****".to_string()),
            )
            .finish()
    }
}

impl CBLiteCredentials {
    pub fn new(username: Option<String>, password: Option<String>) -> Self {
        Self { username, password }
    }
}

#[derive(Debug, Deserialize, Clone, Serialize)]
pub struct ClusterTlsConfig {
    #[serde(rename(deserialize = "tls-enabled", serialize = "tls-enabled"))]
    #[serde(default = "default_as_true")]
    enabled: bool,
    #[serde(rename(deserialize = "tls-cert-path", serialize = "tls-cert-path"))]
    cert_path: Option<String>,
    #[serde(rename(
        deserialize = "tls-accept-all-certs",
        serialize = "tls-accept-all-certs"
    ))]
    #[serde(default)]
    accept_all_certs: bool,
}

impl ClusterTlsConfig {
    pub fn new(enabled: bool, cert_path: Option<String>, accept_all_certs: bool) -> Self {
        Self {
            enabled,
            cert_path,
            accept_all_certs,
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn cert_path(&self) -> &Option<String> {
        &self.cert_path
    }

    pub fn accept_all_certs(&self) -> bool {
        self.accept_all_certs
    }
}

impl Default for ClusterTlsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cert_path: None,
            accept_all_certs: false,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CredentialsFromFile {
    #[allow(dead_code)]
    version: usize,
    #[serde(alias = "cblite", default)]
    syncs: Vec<SyncCredentialsFromFile>,
}

impl CredentialsFromFile {
    /// Builds the credentials from a raw input string.
    pub fn from_str(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }
}

impl Default for CredentialsFromFile {
    fn default() -> Self {
        Self {
            syncs: vec![],
            version: 1,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SyncCredentialsFromFile {
    identifier: String,
    username: Option<String>,
    password: Option<String>,
}

impl SyncCredentialsFromFile {
    fn identifier(&self) -> &str {
        self.identifier.as_ref()
    }
}

fn default_as_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory with a `.cbm` folder holding the given files.
    fn cbm_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cbl-config-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".cbm")).unwrap();
        for (file, content) in files {
            fs::write(dir.join(".cbm").join(file), content).unwrap();
        }
        dir
    }

    #[test]
    fn a_missing_config_is_not_an_error() {
        let dir = cbm_dir("missing", &[]);
        assert!(try_config_from_dot_path(dir.clone()).unwrap().is_none());
        assert!(
            first_found(&[dir.clone()], try_config_from_dot_path)
                .unwrap()
                .is_none()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_valid_config_is_loaded_with_its_location() {
        let dir = cbm_dir("valid", &[("config", "version = 1\n")]);
        let config = try_config_from_dot_path(dir.clone())
            .unwrap()
            .expect("a config");
        assert!(config.location().as_ref().unwrap().ends_with("config"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unusable_config_is_an_error_naming_the_file_instead_of_ending_the_plugin() {
        // no `version`
        let dir = cbm_dir(
            "invalid",
            &[(
                "config",
                "[[syncs]]\nidentifier = \"x\"\nendpoint = \"ws://127.0.0.1:4984\"\n",
            )],
        );
        let problem = try_config_from_dot_path(dir.clone())
            .err()
            .expect("an error");
        assert!(
            problem.contains("Failed to parse the config file"),
            "{problem}"
        );
        assert!(problem.contains("config"), "{problem}");
        assert!(
            problem.contains("version"),
            "the reason is given: {problem}"
        );
        // the search stops at the broken file
        assert!(first_found(&[dir.clone()], try_config_from_dot_path).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unusable_credentials_file_is_an_error_too() {
        let dir = cbm_dir("creds", &[("credentials", "not toml at all = = =")]);
        let problem = try_credentials_from_dot_path(dir.clone())
            .err()
            .expect("an error");
        assert!(
            problem.contains("Failed to parse the credentials file"),
            "{problem}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_first_directory_with_a_config_wins() {
        let first = cbm_dir("first-empty", &[]);
        let second = cbm_dir("second", &[("config", "version = 1\n")]);
        let found = first_found(&[first.clone(), second.clone()], try_config_from_dot_path)
            .unwrap()
            .expect("found in the second");
        assert!(found.location().as_ref().unwrap().starts_with(&second));
        let _ = fs::remove_dir_all(first);
        let _ = fs::remove_dir_all(second);
    }
}
