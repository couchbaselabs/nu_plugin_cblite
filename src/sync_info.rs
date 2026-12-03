use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncInfo {
    pub name: String,
    pub endpoint: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub pinned_server_certificate: Option<String>,
    pub trusted_root_certificates: Option<Vec<String>>,
    pub accept_self_signed_certificates: Option<bool>,
    pub public_port: Option<i32>,
    pub admin_port: Option<i32>,
    pub metrics_port: Option<i32>,
}

impl SyncInfo {
    pub fn new(
        name: String,
        endpoint: String,
        username: Option<String>,
        password: Option<String>,
    ) -> Self {
        Self {
            name,
            endpoint,
            username,
            password,
            pinned_server_certificate: None,
            trusted_root_certificates: None,
            accept_self_signed_certificates: None,
            public_port: None,
            admin_port: None,
            metrics_port: None,
        }
    }

    pub fn new_with_credentials(
        name: String,
        endpoint: String,
        username: String,
        password: String,
    ) -> Self {
        Self {
            name,
            endpoint,
            username: Some(username),
            password: Some(password),
            pinned_server_certificate: None,
            trusted_root_certificates: None,
            accept_self_signed_certificates: None,
            public_port: None,
            admin_port: None,
            metrics_port: None,
        }
    }

    pub fn with_pinned_certificate(mut self, cert_path: String) -> Self {
        self.pinned_server_certificate = Some(cert_path);
        self
    }

    pub fn with_trusted_certificates(mut self, cert_paths: Vec<String>) -> Self {
        self.trusted_root_certificates = Some(cert_paths);
        self
    }

    pub fn with_self_signed_acceptance(mut self, accept: bool) -> Self {
        self.accept_self_signed_certificates = Some(accept);
        self
    }
    pub fn with_public_port(mut self, port: i32) -> Self {
        self.public_port = Some(port);
        self
    }
    pub fn with_admin_port(mut self, port: i32) -> Self {
        self.admin_port = Some(port);
        self
    }
    pub fn with_metrics_port(mut self, port: i32) -> Self {
        self.metrics_port = Some(port);
        self
    }

    pub fn identifier(&self) -> &str {
        &self.name
    }

    pub fn credentials(&self) -> Option<(&str, &str)> {
        match (&self.username, &self.password) {
            (Some(username), Some(password)) => Some((username, password)),
            _ => None,
        }
    }

    pub fn credentials_mut(&mut self) -> Option<(&mut String, &mut String)> {
        match (&mut self.username, &mut self.password) {
            (Some(username), Some(password)) => Some((username, password)),
            _ => None,
        }
    }
}
