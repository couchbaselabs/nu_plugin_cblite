//! TLS and client authentication for P2P listeners (`cbl listener start` / `start-bg`), and the
//! client certificate option of the commands that connect to them.
//!
//! A listener without these options accepts anyone, in clear text. The options are:
//!
//! | flag                                | effect                                                  |
//! |-------------------------------------|---------------------------------------------------------|
//! | `--tls`                             | serve `wss://` with a new self-signed certificate       |
//! | `--tls-cert` + `--tls-key`          | serve `wss://` with your own certificate                |
//! | `--username` + `--password`         | clients must send these (HTTP basic authentication)     |
//! | `--client-ca`                       | clients must present a certificate signed by this CA    |

use couchbase_lite::{Cert, KeyPair, ListenerAuthenticator, MutableDict, TLSIdentity};
use nu_plugin::{EngineInterface, EvaluatedCall};
use nu_protocol::{LabeledError, Signature, Span, SyntaxShape};

/// What was asked for with the flags, before anything is created.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ListenerSecurityOptions {
    pub tls: bool,
    pub tls_cn: Option<String>,
    pub tls_cert_out: Option<String>,
    pub tls_cert: Option<String>,
    pub tls_key: Option<String>,
    pub tls_key_password: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub client_ca: Option<String>,
}

/// Adds the security flags to the signature of a listener command.
pub fn add_flags(signature: Signature) -> Signature {
    signature
        .switch("tls", "Serve over TLS (wss://) with a new self-signed certificate", None)
        .named("tls-cn", SyntaxShape::String, "Common name of the certificate made by --tls (default: localhost)", None)
        .named("tls-cert-out", SyntaxShape::String, "Write the certificate made by --tls (PEM) to this file, for clients to pin with --pinned-cert", None)
        .named("tls-cert", SyntaxShape::String, "Serve over TLS with the certificate (chain) in this PEM or DER file; needs --tls-key", None)
        .named("tls-key", SyntaxShape::String, "Private key (PEM or DER file) of --tls-cert", None)
        .named("tls-key-password", SyntaxShape::String, "Password of the private key", None)
        .named("username", SyntaxShape::String, "Require this user name from clients; needs --password (use it with TLS)", None)
        .named("password", SyntaxShape::String, "The password clients must send", None)
        .named("client-ca", SyntaxShape::String, "Require client certificates signed by the CA certificate in this file; needs TLS", None)
}

impl ListenerSecurityOptions {
    /// Reads the flags; the file paths are resolved against the user's current directory.
    pub fn from_call(engine: &EngineInterface, call: &EvaluatedCall) -> Result<Self, LabeledError> {
        let file = |name: &str| -> Result<Option<String>, LabeledError> {
            Ok(call
                .get_flag::<String>(name)?
                .map(|p| crate::paths::resolve_path(engine, &p)))
        };
        Ok(Self {
            tls: call.has_flag("tls")?,
            tls_cn: call.get_flag("tls-cn")?,
            tls_cert_out: file("tls-cert-out")?,
            tls_cert: file("tls-cert")?,
            tls_key: file("tls-key")?,
            tls_key_password: call.get_flag("tls-key-password")?,
            username: call.get_flag("username")?,
            password: call.get_flag("password")?,
            client_ca: file("client-ca")?,
        })
    }

    /// Whether the listener will use TLS.
    pub fn uses_tls(&self) -> bool {
        self.tls || self.tls_cert.is_some()
    }

    /// Rejects flag combinations that make no sense, before anything is created.
    pub fn validate(&self, span: Span) -> Result<(), LabeledError> {
        let bad = |what: &str, label: &str| {
            Err(LabeledError::new(what.to_string()).with_label(label.to_string(), span))
        };
        if self.tls && self.tls_cert.is_some() {
            return bad(
                "--tls and --tls-cert can't be combined",
                "use --tls for a generated certificate, or --tls-cert and --tls-key for your own",
            );
        }
        if self.tls_cert.is_some() != self.tls_key.is_some() {
            return bad(
                "--tls-cert and --tls-key go together",
                "give both the certificate and its private key",
            );
        }
        if self.tls_key_password.is_some() && self.tls_key.is_none() {
            return bad(
                "--tls-key-password needs --tls-key",
                "no private key was given",
            );
        }
        if !self.tls && (self.tls_cn.is_some() || self.tls_cert_out.is_some()) {
            return bad(
                "--tls-cn and --tls-cert-out only apply to a certificate made by --tls",
                "add --tls",
            );
        }
        if self.username.is_some() != self.password.is_some() {
            return bad(
                "--username and --password go together",
                "give both, or neither",
            );
        }
        if self.client_ca.is_some() && self.username.is_some() {
            return bad(
                "--client-ca and --username can't be combined",
                "a listener checks either passwords or client certificates",
            );
        }
        if self.client_ca.is_some() && !self.uses_tls() {
            return bad(
                "--client-ca needs TLS",
                "client certificates are only exchanged over TLS: add --tls or --tls-cert",
            );
        }
        Ok(())
    }

    /// Creates the identity and authenticator the options describe.
    pub fn build(&self, span: Span) -> Result<ListenerSecurity, LabeledError> {
        self.validate(span)?;

        let identity = if self.tls {
            let mut attributes = MutableDict::new();
            attributes
                .at("CN")
                .put_string(self.tls_cn.as_deref().unwrap_or("localhost"));
            let identity = TLSIdentity::create(true, &attributes, None, None).map_err(|e| {
                LabeledError::new("Failed to create the TLS certificate")
                    .with_label(e.to_string(), span)
            })?;
            if let Some(path) = &self.tls_cert_out {
                std::fs::write(path, identity.certificates().data(true)).map_err(|e| {
                    LabeledError::new("Failed to write the certificate")
                        .with_label(format!("{path}: {e}"), span)
                })?;
            }
            Some(identity)
        } else if let (Some(cert), Some(key)) = (&self.tls_cert, &self.tls_key) {
            Some(load_identity(
                cert,
                key,
                self.tls_key_password.as_deref(),
                span,
            )?)
        } else {
            None
        };

        let (authenticator, authentication) = if let (Some(user), Some(password)) =
            (self.username.clone(), self.password.clone())
        {
            let authenticator = ListenerAuthenticator::password(move |u, p| {
                // `&`, not `&&`: both comparisons always run
                same(&u, &user) & same(&p, &password)
            });
            (Some(authenticator), Authentication::Password)
        } else if let Some(path) = &self.client_ca {
            let ca = std::fs::read(path).map_err(|e| {
                LabeledError::new("Failed to read the client CA certificate")
                    .with_label(format!("{path}: {e}"), span)
            })?;
            let ca = Cert::from_data(&ca).map_err(|e| {
                LabeledError::new("Invalid client CA certificate").with_label(e.to_string(), span)
            })?;
            (
                Some(ListenerAuthenticator::certificate_with_root_certs(ca)),
                Authentication::ClientCertificate,
            )
        } else {
            (None, Authentication::None)
        };

        Ok(ListenerSecurity {
            tls: identity.is_some(),
            authentication,
            identity,
            authenticator,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authentication {
    None,
    Password,
    ClientCertificate,
}

impl Authentication {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Password => "password",
            Self::ClientCertificate => "client certificate",
        }
    }
}

/// The security settings of a listener, ready to be put in its configuration.
pub struct ListenerSecurity {
    pub identity: Option<TLSIdentity>,
    pub authenticator: Option<ListenerAuthenticator>,
    pub tls: bool,
    pub authentication: Authentication,
}

impl ListenerSecurity {
    /// What to tell the user about the weak spots of this setup.
    pub fn warnings(&self) -> Vec<String> {
        match (self.tls, self.authentication) {
            (false, Authentication::None) => vec![
                "WARNING: this listener is open: anyone who can reach it can read and change the exposed collections, and nothing is encrypted. Use --tls with --username/--password or --client-ca.".to_string(),
            ],
            (false, Authentication::Password) => vec![
                "WARNING: without --tls the password is sent in clear text.".to_string(),
            ],
            (true, Authentication::None) => vec![
                "WARNING: no authentication: any client can connect. Use --username/--password or --client-ca.".to_string(),
            ],
            _ => vec![],
        }
    }

    /// A short description such as `wss, password authentication`.
    pub fn summary(&self) -> String {
        format!(
            "{}, authentication: {}",
            if self.tls { "wss (TLS)" } else { "ws (no TLS)" },
            self.authentication.name()
        )
    }
}

/// Loads a TLS identity from a certificate (chain) file and its private key file (PEM or DER).
/// Also used for the client certificate of the commands that connect to a listener.
pub fn load_identity(
    cert_path: &str,
    key_path: &str,
    key_password: Option<&str>,
    span: Span,
) -> Result<TLSIdentity, LabeledError> {
    let read = |path: &str, what: &str| {
        std::fs::read(path).map_err(|e| {
            LabeledError::new(format!("Failed to read the {what}"))
                .with_label(format!("{path}: {e}"), span)
        })
    };
    let cert = Cert::from_data(&read(cert_path, "certificate")?).map_err(|e| {
        LabeledError::new("Invalid certificate").with_label(format!("{cert_path}: {e}"), span)
    })?;
    let key = KeyPair::from_private_key_data(&read(key_path, "private key")?, key_password)
        .map_err(|e| {
            LabeledError::new("Invalid private key").with_label(format!("{key_path}: {e}"), span)
        })?;
    TLSIdentity::with_key_pair_and_certs(&key, &cert).map_err(|e| {
        LabeledError::new("The certificate and the private key don't match")
            .with_label(e.to_string(), span)
    })
}

/// Compares two strings in a time that doesn't depend on where they differ.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut difference = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        difference |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span() -> Span {
        Span::unknown()
    }

    fn options() -> ListenerSecurityOptions {
        ListenerSecurityOptions::default()
    }

    fn rejected(options: ListenerSecurityOptions) -> String {
        format!("{:?}", options.validate(span()).unwrap_err())
    }

    #[test]
    fn nothing_asked_is_valid_and_open() {
        assert!(options().validate(span()).is_ok());
        let security = options().build(span()).unwrap();
        assert!(!security.tls);
        assert_eq!(security.authentication, Authentication::None);
        assert!(security.identity.is_none() && security.authenticator.is_none());
        assert!(security.warnings()[0].contains("open"));
    }

    #[test]
    fn combinations_that_make_no_sense_are_rejected() {
        let some = |s: &str| Some(s.to_string());
        assert!(
            rejected(ListenerSecurityOptions {
                tls: true,
                tls_cert: some("c"),
                tls_key: some("k"),
                ..options()
            })
            .contains("can't be combined")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                tls_cert: some("c"),
                ..options()
            })
            .contains("go together")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                tls_key: some("k"),
                ..options()
            })
            .contains("go together")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                tls_cn: some("x"),
                ..options()
            })
            .contains("--tls-cn")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                username: some("u"),
                ..options()
            })
            .contains("--username")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                password: some("p"),
                ..options()
            })
            .contains("--username")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                client_ca: some("ca"),
                ..options()
            })
            .contains("needs TLS")
        );
        assert!(
            rejected(ListenerSecurityOptions {
                tls: true,
                client_ca: some("ca"),
                username: some("u"),
                password: some("p"),
                ..options()
            })
            .contains("can't be combined")
        );
    }

    #[test]
    fn warnings_name_the_weak_spots() {
        let secure = ListenerSecurity {
            identity: None,
            authenticator: None,
            tls: true,
            authentication: Authentication::Password,
        };
        assert!(secure.warnings().is_empty());
        let plain_password = ListenerSecurity {
            identity: None,
            authenticator: None,
            tls: false,
            authentication: Authentication::Password,
        };
        assert!(plain_password.warnings()[0].contains("clear text"));
        let no_auth = ListenerSecurity {
            identity: None,
            authenticator: None,
            tls: true,
            authentication: Authentication::None,
        };
        assert!(no_auth.warnings()[0].contains("no authentication"));
        assert_eq!(secure.summary(), "wss (TLS), authentication: password");
    }

    #[test]
    fn strings_compare_by_content() {
        assert!(same("secret", "secret"));
        assert!(same("", ""));
        assert!(!same("secret", "secreT"));
        assert!(!same("secret", "secret2"));
        assert!(!same("secret2", "secret"));
        assert!(!same("", "x"));
    }

    #[test]
    fn tls_makes_an_identity_and_writes_its_certificate() {
        let dir = std::env::temp_dir().join(format!("cbl-listener-sec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cert_file = dir.join("server.pem");
        let security = ListenerSecurityOptions {
            tls: true,
            tls_cn: Some("peer.test".into()),
            tls_cert_out: Some(cert_file.to_string_lossy().into_owned()),
            username: Some("u".into()),
            password: Some("p".into()),
            ..options()
        }
        .build(span())
        .unwrap();
        assert!(security.tls && security.identity.is_some() && security.authenticator.is_some());
        assert!(security.warnings().is_empty());
        let pem = std::fs::read_to_string(&cert_file).unwrap();
        assert!(pem.contains("BEGIN CERTIFICATE"), "{pem}");
        // The file is a certificate a client can load, for the same identity
        let loaded = Cert::from_data(pem.as_bytes()).unwrap();
        assert_eq!(
            loaded.subject_name_component("CN").as_deref(),
            Some("peer.test")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_files_are_reported_with_their_path() {
        let err = format!(
            "{:?}",
            ListenerSecurityOptions {
                client_ca: Some("no-such-ca.pem".into()),
                tls: true,
                ..options()
            }
            .build(span())
            .err()
            .expect("a missing CA file is an error")
        );
        assert!(err.contains("no-such-ca.pem"), "{err}");
        assert!(load_identity("no-cert.pem", "no-key.pem", None, span()).is_err());
    }
}
