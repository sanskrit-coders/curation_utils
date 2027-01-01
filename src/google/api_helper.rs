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
use yup_oauth2::authenticator_delegate::InstalledFlowDelegate;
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

pub fn is_yup_oauth2_cache_with_scopes(path: &Path, scopes: &[&str]) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(Value::Array(entries)) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let entry_has_token = |entry: &Value| -> bool {
        let Some(tok) = entry.get("token").and_then(|t| t.as_object()) else {
            return false;
        };
        let has_nonempty = |key: &str| {
            tok.get(key)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
        };
        has_nonempty("refresh_token") || has_nonempty("access_token")
    };
    if scopes.is_empty() {
        return entries.iter().any(entry_has_token);
    }
    scopes.iter().all(|req| {
        entries.iter().any(|entry| {
            entry_has_token(entry)
                && entry
                    .get("scopes")
                    .and_then(|s| s.as_array())
                    .is_some_and(|arr| arr.iter().any(|item| item.as_str() == Some(*req)))
        })
    })
}

struct NonInteractiveFlowDelegate;

impl InstalledFlowDelegate for NonInteractiveFlowDelegate {
    fn present_user_url<'a>(
        &'a self,
        _url: &'a str,
        _need_code: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = std::result::Result<String, String>> + Send + 'a>> {
        Box::pin(async {
            Err("Interactive OAuth consent required; run auth interactively first.".to_string())
        })
    }
}

pub const DEFAULT_PERSONAL_TOKEN_REL: &str =
    "~/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/personal_tokens.json";
pub const ALL_PERSONAL_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/drive",
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://www.googleapis.com/auth/gmail.send",
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/youtube.force-ssl",
    "https://www.googleapis.com/auth/calendar",
    "https://www.googleapis.com/auth/contacts.readonly",
    "https://www.googleapis.com/auth/webmasters",
    "https://www.googleapis.com/auth/siteverification",
];

fn expand_tilde_local(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

fn try_authorized_user_path(tok_path: &Path, scopes: &[&str]) -> Option<AuthorizedUserSecret> {
    if !tok_path.exists() || !is_authorized_user_json(tok_path) {
        return None;
    }
    let raw = std::fs::read_to_string(tok_path).ok()?;
    let mut val: Value = serde_json::from_str(&raw).ok()?;
    let has_required_scopes = match val.get("scopes").and_then(|s| s.as_array()) {
        Some(arr) if !scopes.is_empty() => {
            let cached: Vec<&str> = arr.iter().filter_map(|x| x.as_str()).collect();
            scopes.iter().all(|req| cached.contains(req))
        }
        _ => true,
    };
    if !has_required_scopes {
        return None;
    }
    if let Some(obj) = val.as_object_mut() {
        obj.entry("type".to_string())
            .or_insert_with(|| Value::String("authorized_user".to_string()));
    }
    serde_json::from_value(val).ok()
}

fn personal_token_candidates(token_file_path: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(v) = std::env::var("GOOGLE_PERSONAL_TOKEN_PATH") {
        let t = v.trim();
        if !t.is_empty() {
            out.push(expand_tilde_local(t));
        }
    }
    if let Some(p) = token_file_path.and_then(|t| t.parent()) {
        out.push(p.join("personal_tokens.json"));
    }
    out.push(expand_tilde_local(DEFAULT_PERSONAL_TOKEN_REL));
    out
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
        if let Some(secret) = try_authorized_user_path(tok_path, scopes) {
            return AuthorizedUserAuthenticator::builder(secret)
                .build()
                .await
                .map_err(|e| auth_err(format!("AuthorizedUser auth failed: {e}")));
        }
    }

    for cand in personal_token_candidates(token_file_path) {
        if Some(cand.as_path()) != token_file_path {
            if let Some(secret) = try_authorized_user_path(&cand, scopes) {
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
    let has_cached_yup = token_file_path
        .is_some_and(|p| p.exists() && is_yup_oauth2_cache_with_scopes(p, scopes));
    if !interactive && !has_cached_yup {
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
    if !interactive {
        builder = builder.flow_delegate(Box::new(NonInteractiveFlowDelegate));
    }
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

    #[test]
    fn test_is_yup_oauth2_cache_with_scopes() {
        let dir = std::env::temp_dir().join(format!("cu_api_helper_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tok_path = dir.join("gmail_tokens.json");
        let cache = serde_json::json!([
            {
                "scopes": ["https://www.googleapis.com/auth/gmail.readonly"],
                "token": {"access_token": "a1", "refresh_token": "r1"}
            },
            {
                "scopes": ["https://www.googleapis.com/auth/gmail.send"],
                "token": {"access_token": "a2", "refresh_token": "r2"}
            }
        ]);
        std::fs::write(&tok_path, cache.to_string()).unwrap();
        assert!(!is_authorized_user_json(&tok_path));
        assert!(is_yup_oauth2_cache_with_scopes(
            &tok_path,
            &[
                "https://www.googleapis.com/auth/gmail.readonly",
                "https://www.googleapis.com/auth/gmail.send",
            ]
        ));
        assert!(!is_yup_oauth2_cache_with_scopes(
            &tok_path,
            &["https://www.googleapis.com/auth/gmail.modify"]
        ));
        assert!(is_yup_oauth2_cache_with_scopes(&tok_path, &[]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_build_authenticator_non_interactive_accepts_yup_cache_and_rejects_missing_scope() {
        let dir = std::env::temp_dir().join(format!("cu_api_helper_auth_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cs_path = dir.join("client.json");
        let cs = serde_json::json!({
            "installed": {
                "client_id": "cid",
                "client_secret": "csec",
                "auth_uri": "https://accounts.google.com/o/oauth2/auth",
                "token_uri": "https://oauth2.googleapis.com/token",
                "redirect_uris": ["http://localhost"]
            }
        });
        std::fs::write(&cs_path, cs.to_string()).unwrap();

        let tok_path = dir.join("tokens.json");
        let cache = serde_json::json!([
            {
                "scopes": ["https://www.googleapis.com/auth/gmail.readonly"],
                "token": {"access_token": "a1", "refresh_token": "r1"}
            }
        ]);
        std::fs::write(&tok_path, cache.to_string()).unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let ok = rt.block_on(build_authenticator(
            None,
            Some(&tok_path),
            Some(&cs_path),
            &["https://www.googleapis.com/auth/gmail.readonly"],
            false,
        ));
        assert!(ok.is_ok(), "expected cached yup-oauth2 token to succeed non-interactively");

        let err = rt.block_on(build_authenticator(
            None,
            Some(&tok_path),
            Some(&cs_path),
            &["https://www.googleapis.com/auth/gmail.modify"],
            false,
        ));
        assert!(err.is_err(), "expected missing scope to fail non-interactively");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
