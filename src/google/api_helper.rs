//! Shared Google OAuth 2.0, service-account, and API request builders (`yup-oauth2`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use yup_oauth2::authenticator::Authenticator;
use yup_oauth2::authorized_user::AuthorizedUserSecret;
use yup_oauth2::{
    self, AuthorizedUserAuthenticator, InstalledFlowAuthenticator, InstalledFlowReturnMethod,
    ServiceAccountAuthenticator,
};

use crate::file_helper::FileHelperError;

pub type Result<T> = std::result::Result<T, FileHelperError>;
pub type HttpsClientConnector = HttpsConnector<HttpConnector>;
pub type HyperClient = Client<HttpsClientConnector, http_body_util::Full<bytes::Bytes>>;

fn auth_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

#[allow(deprecated)]
pub fn ensure_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn build_https_connector() -> Result<HttpsClientConnector> {
    ensure_crypto_provider();
    hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()
        .map_err(|e| auth_err(format!("TLS native roots failed: {e}")))?
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build()
        .pipe(Ok)
}

trait Pipe: Sized {
    fn pipe<U>(self, f: impl FnOnce(Self) -> U) -> U {
        f(self)
    }
}
impl<T> Pipe for T {}

pub fn build_hyper_client<B>() -> Result<Client<HttpsClientConnector, B>>
where
    B: hyper::body::Body + Send,
    B::Data: Send,
{
    let connector = build_https_connector()?;
    Ok(Client::builder(TokioExecutor::new()).build(connector))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizedUserJson {
    pub token: Option<String>,
    pub refresh_token: String,
    pub token_uri: String,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: Option<Vec<String>>,
    #[serde(rename = "type")]
    pub key_type: Option<String>,
}

pub fn is_authorized_user_json(path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    val.is_object()
        && val.get("refresh_token").is_some()
        && val.get("client_id").is_some()
        && val.get("client_secret").is_some()
}

pub async fn build_authenticator(
    service_account_file: Option<&Path>,
    token_file_path: Option<&Path>,
    client_secrets_file: Option<&Path>,
    scopes: &[&str],
    interactive: bool,
) -> Result<Authenticator<HttpsClientConnector>> {
    ensure_crypto_provider();

    if let Some(sa_path) = service_account_file {
        if sa_path.exists() {
            let key = yup_oauth2::read_service_account_key(sa_path)
                .await
                .map_err(|e| auth_err(format!("Failed reading service account {}: {e}", sa_path.display())))?;
            return ServiceAccountAuthenticator::builder(key)
                .build()
                .await
                .map_err(|e| auth_err(format!("Service account auth failed: {e}")));
        }
    }

    if let Some(tok_path) = token_file_path {
        if tok_path.exists() && is_authorized_user_json(tok_path) {
            let raw = std::fs::read_to_string(tok_path)?;
            let mut val: Value = serde_json::from_str(&raw)
                .map_err(|e| auth_err(format!("Invalid token JSON {}: {e}", tok_path.display())))?;
            let has_required_scopes = match val.get("scopes").and_then(|s| s.as_array()) {
                Some(arr) if !scopes.is_empty() => {
                    let cached: Vec<&str> = arr.iter().filter_map(|x| x.as_str()).collect();
                    scopes.iter().all(|req| cached.contains(req))
                }
                _ => true,
            };
            if has_required_scopes {
                if let Some(obj) = val.as_object_mut() {
                    obj.entry("type".to_string())
                        .or_insert_with(|| Value::String("authorized_user".to_string()));
                }
                let secret: AuthorizedUserSecret = serde_json::from_value(val)
                    .map_err(|e| auth_err(format!("Invalid authorized_user JSON: {e}")))?;
                return AuthorizedUserAuthenticator::builder(secret)
                    .build()
                    .await
                    .map_err(|e| auth_err(format!("AuthorizedUser auth failed: {e}")));
            }
        }
    }

    let cs_path = client_secrets_file.ok_or_else(|| {
        auth_err("client_secrets_file is required when no valid cached token exists")
    })?;
    if !cs_path.exists() {
        return Err(auth_err(format!(
            "Google OAuth client-secrets file not found: {}",
            cs_path.display()
        )));
    }
    if !interactive {
        let tok_disp = token_file_path
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".to_string());
        return Err(auth_err(format!(
            "Valid OAuth credentials not found at {tok_disp}. Run auth interactively first."
        )));
    }

    let app_secret = yup_oauth2::read_application_secret(cs_path)
        .await
        .map_err(|e| auth_err(format!("Failed reading {}: {e}", cs_path.display())))?;

    let mut builder = InstalledFlowAuthenticator::builder(
        app_secret,
        InstalledFlowReturnMethod::HTTPRedirect,
    );
    if let Some(tok) = token_file_path {
        if let Some(parent) = tok.parent() {
            std::fs::create_dir_all(parent)?;
        }
        builder = builder.persist_tokens_to_disk(PathBuf::from(tok));
    }
    builder
        .build()
        .await
        .map_err(|e| auth_err(format!("InstalledFlow auth failed: {e}")))
}

/// Build a nested JSON object from flat dotted properties like `snippet.title` or `snippet.tags[]`.
pub fn get_api_request_dict(properties: &BTreeMap<String, Value>) -> Value {
    let mut root = Map::new();
    for (p, raw_val) in properties {
        let parts: Vec<&str> = p.split('.').collect();
        insert_dotted(&mut root, &parts, raw_val);
    }
    Value::Object(root)
}

fn is_non_empty(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_i64() != Some(0) && n.as_f64() != Some(0.0),
    }
}

fn insert_dotted(curr: &mut Map<String, Value>, parts: &[&str], raw_val: &Value) {
    if parts.is_empty() {
        return;
    }
    let raw_key = parts[0];
    let (key, is_array) = if let Some(stripped) = raw_key.strip_suffix("[]") {
        (stripped, true)
    } else {
        (raw_key, false)
    };

    if parts.len() == 1 {
        if is_non_empty(raw_val) {
            if is_array {
                if let Some(s) = raw_val.as_str() {
                    let arr = s
                        .split(',')
                        .map(|x| Value::String(x.to_string()))
                        .collect();
                    curr.insert(key.to_string(), Value::Array(arr));
                } else {
                    curr.insert(key.to_string(), raw_val.clone());
                }
            } else {
                curr.insert(key.to_string(), raw_val.clone());
            }
        }
    } else {
        let entry = curr
            .entry(key.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(ref mut child) = entry {
            insert_dotted(child, &parts[1..], raw_val);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_api_request_dict() {
        let mut props = BTreeMap::new();
        props.insert("id".into(), Value::String("abc".into()));
        props.insert("snippet.title".into(), Value::String("Title".into()));
        props.insert("snippet.tags[]".into(), Value::String("a,b".into()));
        props.insert("snippet.empty".into(), Value::String("".into()));
        let built = get_api_request_dict(&props);
        assert_eq!(built["id"], "abc");
        assert_eq!(built["snippet"]["title"], "Title");
        assert_eq!(built["snippet"]["tags"], serde_json::json!(["a", "b"]));
        assert!(built["snippet"].get("empty").is_none());
    }
}
