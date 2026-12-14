//! X (x.com / Twitter API v2) OAuth 2.0 PKCE & OAuth 1.0a posting helper.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64_STD;
use base64::Engine;
use hmac::{Hmac, Mac};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use sha1::Sha1;

use crate::file_helper::FileHelperError;
use crate::social::oauth::{
    build_authorize_url, default_social_token_file, generate_pkce_pair, load_json_cache,
    load_toml_section, random_urlsafe_state, run_localhost_oauth_callback, save_json_cache,
};

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const AUTHORIZE_URL: &str = "https://x.com/i/oauth2/authorize";
pub const TOKEN_URL: &str = "https://api.x.com/2/oauth2/token";
pub const USERS_ME_URL: &str = "https://api.x.com/2/users/me";
pub const TWEETS_URL: &str = "https://api.x.com/2/tweets";
pub const DEFAULT_REDIRECT_URI: &str = "http://localhost:18766/callback";
pub const DEFAULT_SCOPES: &[&str] = &["tweet.read", "tweet.write", "users.read", "offline.access"];

const OAUTH_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn x_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn default_token_file() -> String {
    default_social_token_file("x_tokens.json", None)
}

#[derive(Debug, Clone)]
pub struct OAuth1Creds {
    pub consumer_api_key: String,
    pub consumer_api_secret_key: String,
    pub access_token: String,
    pub access_token_secret: String,
}

impl OAuth1Creds {
    pub fn authorization_header(&self, method: &str, url: &str) -> Result<String> {
        let parsed = url::Url::parse(url).map_err(|e| x_err(e.to_string()))?;
        let base_url = format!(
            "{}://{}{}",
            parsed.scheme(),
            parsed.host_str().unwrap_or(""),
            parsed.path()
        );
        let nonce = random_urlsafe_state(16);
        let ts = now_secs().to_string();

        let mut sig_params: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in parsed.query_pairs() {
            sig_params.insert(k.into_owned(), v.into_owned());
        }
        sig_params.insert("oauth_consumer_key".into(), self.consumer_api_key.clone());
        sig_params.insert("oauth_nonce".into(), nonce.clone());
        sig_params.insert("oauth_signature_method".into(), "HMAC-SHA1".into());
        sig_params.insert("oauth_timestamp".into(), ts.clone());
        sig_params.insert("oauth_token".into(), self.access_token.clone());
        sig_params.insert("oauth_version".into(), "1.0".into());

        let param_str = sig_params
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    utf8_percent_encode(k, OAUTH_ENCODE_SET),
                    utf8_percent_encode(v, OAUTH_ENCODE_SET)
                )
            })
            .collect::<Vec<_>>()
            .join("&");

        let base_string = format!(
            "{}&{}&{}",
            method.to_uppercase(),
            utf8_percent_encode(&base_url, OAUTH_ENCODE_SET),
            utf8_percent_encode(&param_str, OAUTH_ENCODE_SET)
        );
        let signing_key = format!(
            "{}&{}",
            utf8_percent_encode(&self.consumer_api_secret_key, OAUTH_ENCODE_SET),
            utf8_percent_encode(&self.access_token_secret, OAUTH_ENCODE_SET)
        );

        let mut mac = Hmac::<Sha1>::new_from_slice(signing_key.as_bytes())
            .map_err(|e| x_err(e.to_string()))?;
        mac.update(base_string.as_bytes());
        let signature = B64_STD.encode(mac.finalize().into_bytes());

        Ok(format!(
            "OAuth oauth_consumer_key=\"{}\", oauth_nonce=\"{}\", oauth_signature=\"{}\", oauth_signature_method=\"HMAC-SHA1\", oauth_timestamp=\"{}\", oauth_token=\"{}\", oauth_version=\"1.0\"",
            utf8_percent_encode(&self.consumer_api_key, OAUTH_ENCODE_SET),
            utf8_percent_encode(&nonce, OAUTH_ENCODE_SET),
            utf8_percent_encode(&signature, OAUTH_ENCODE_SET),
            ts,
            utf8_percent_encode(&self.access_token, OAUTH_ENCODE_SET),
        ))
    }
}

pub fn extract_oauth1_creds(source: Option<&Map<String, Value>>) -> Option<OAuth1Creds> {
    let src = source?;
    let mut merged = src.clone();
    if let Some(Value::Object(nested)) = src.get("gen") {
        for (k, v) in nested {
            merged.insert(k.clone(), v.clone());
        }
    }
    let pick = |keys: &[&str]| -> String {
        for k in keys {
            if let Some(s) = merged.get(*k).and_then(|v| v.as_str()) {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
        String::new()
    };
    let ck = pick(&["consumer_api_key", "consumer_key", "api_key"]);
    let cs = pick(&[
        "consumer_api_secret_key",
        "consumer_secret",
        "api_key_sec",
        "api_secret",
    ]);
    let at = pick(&["access_token"]);
    let ats = pick(&["access_token_secret", "access_token_sec"]);
    if !ck.is_empty() && !cs.is_empty() && !at.is_empty() && !ats.is_empty() {
        Some(OAuth1Creds {
            consumer_api_key: ck,
            consumer_api_secret_key: cs,
            access_token: at,
            access_token_secret: ats,
        })
    } else {
        None
    }
}

pub fn authorize_pkce(
    client_id: Option<&str>,
    client_secret: Option<&str>,
    redirect_uri: Option<&str>,
    scopes: &[&str],
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
    timeout_seconds: u64,
) -> Result<Map<String, Value>> {
    let section = load_toml_section("x", tokens_toml);
    let cid = client_id
        .or_else(|| section.get("client_id").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let csec = client_secret
        .or_else(|| section.get("client_secret").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let redir = redirect_uri
        .or_else(|| section.get("redirect_uri").and_then(|v| v.as_str()))
        .unwrap_or(DEFAULT_REDIRECT_URI)
        .trim()
        .to_string();
    if cid.is_empty() {
        return Err(x_err(
            "X OAuth 2.0 requires `client_id` under `[x]` in tokens.toml (or `--client-id`).",
        ));
    }

    let (verifier, challenge) = generate_pkce_pair();
    let state = random_urlsafe_state(24);
    let params = vec![
        ("response_type".into(), "code".into()),
        ("client_id".into(), cid.clone()),
        ("redirect_uri".into(), redir.clone()),
        ("scope".into(), scopes.join(" ")),
        ("state".into(), state.clone()),
        ("code_challenge".into(), challenge),
        ("code_challenge_method".into(), "S256".into()),
    ];
    let url = build_authorize_url(AUTHORIZE_URL, &params);
    let code = run_localhost_oauth_callback(&url, &redir, &state, timeout_seconds, true)?;

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| x_err(e.to_string()))?;
    let mut req = client.post(TOKEN_URL).form(&[
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redir.as_str()),
        ("client_id", cid.as_str()),
        ("code_verifier", verifier.as_str()),
    ]);
    if !csec.is_empty() {
        req = req.basic_auth(&cid, Some(&csec));
    }
    let resp = req
        .send()
        .map_err(|e| x_err(format!("X token exchange failed: {e}")))?
        .error_for_status()
        .map_err(|e| x_err(format!("X token HTTP error: {e}")))?;
    let mut tok: Map<String, Value> = resp
        .json::<Value>()
        .map_err(|e| x_err(e.to_string()))?
        .as_object()
        .cloned()
        .unwrap_or_default();
    let expires_in = tok.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(7200);
    tok.insert("client_id".into(), Value::String(cid));
    tok.insert("expires_at".into(), Value::Number((now_secs() + expires_in).into()));
    let tf = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    save_json_cache(&tf, &tok)?;
    Ok(tok)
}

pub fn refresh_pkce_token(
    cached: &Map<String, Value>,
    client_secret: Option<&str>,
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<Map<String, Value>> {
    let section = load_toml_section("x", tokens_toml);
    let cid = cached
        .get("client_id")
        .or_else(|| section.get("client_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let csec = client_secret
        .or_else(|| section.get("client_secret").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let refresh_tok = cached
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if cid.is_empty() || refresh_tok.is_empty() {
        return Err(x_err(
            "Cannot refresh X OAuth 2.0 token without client_id and refresh_token.",
        ));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| x_err(e.to_string()))?;
    let mut req = client.post(TOKEN_URL).form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_tok.as_str()),
        ("client_id", cid.as_str()),
    ]);
    if !csec.is_empty() {
        req = req.basic_auth(&cid, Some(&csec));
    }
    let resp = req
        .send()
        .map_err(|e| x_err(format!("X refresh failed: {e}")))?
        .error_for_status()
        .map_err(|e| x_err(format!("X refresh HTTP error: {e}")))?;
    let mut tok: Map<String, Value> = resp
        .json::<Value>()
        .map_err(|e| x_err(e.to_string()))?
        .as_object()
        .cloned()
        .unwrap_or_default();
    let expires_in = tok.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(7200);
    tok.insert("client_id".into(), Value::String(cid));
    tok.insert("expires_at".into(), Value::Number((now_secs() + expires_in).into()));
    let tf = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    save_json_cache(&tf, &tok)?;
    Ok(tok)
}

pub enum XAuth {
    OAuth2(String),
    OAuth1(OAuth1Creds),
}

pub fn resolve_auth(
    oauth1_json: Option<&str>,
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<XAuth> {
    let section = load_toml_section("x", tokens_toml);
    if oauth1_json.is_none() {
        let tf = token_file
            .map(str::to_string)
            .unwrap_or_else(default_token_file);
        if let Some(mut cached) = load_json_cache(&tf)? {
            if let Some(tok) = cached.get("access_token").and_then(|v| v.as_str()).map(str::to_string) {
                let expires_at = cached.get("expires_at").and_then(|v| v.as_i64()).unwrap_or(0);
                if expires_at > 0
                    && expires_at <= now_secs() + 60
                    && cached.get("refresh_token").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty())
                {
                    cached = refresh_pkce_token(&cached, None, token_file, tokens_toml)?;
                    return Ok(XAuth::OAuth2(
                        cached["access_token"].as_str().unwrap_or("").to_string(),
                    ));
                }
                return Ok(XAuth::OAuth2(tok));
            }
        }
    }

    let source = if let Some(path) = oauth1_json {
        load_json_cache(path)?
    } else {
        Some(section)
    };
    if let Some(creds) = extract_oauth1_creds(source.as_ref()) {
        return Ok(XAuth::OAuth1(creds));
    }

    Err(x_err(
        "No valid X user-context credentials found. App-only Bearer tokens cannot post to X; configure `[x].client_id` (OAuth 2.0 PKCE) or add OAuth 1.0a `access_token` + `access_token_secret` alongside `api_key`/`api_key_sec` under `[x.gen]` in tokens.toml.",
    ))
}

pub fn build_post_payload(text: &str, reply_to_id: Option<&str>) -> Result<Value> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return Err(x_err("X post text must be non-empty."));
    }
    let mut payload = json!({ "text": cleaned });
    if let Some(rid) = reply_to_id {
        let r = rid.trim();
        if !r.is_empty() {
            payload["reply"] = json!({ "in_reply_to_tweet_id": r });
        }
    }
    Ok(payload)
}

pub fn whoami(
    oauth1_json: Option<&str>,
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<Value> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| x_err(e.to_string()))?;
    let req = match resolve_auth(oauth1_json, token_file, tokens_toml)? {
        XAuth::OAuth2(bearer) => client.get(USERS_ME_URL).bearer_auth(bearer),
        XAuth::OAuth1(c) => client
            .get(USERS_ME_URL)
            .header("Authorization", c.authorization_header("GET", USERS_ME_URL)?),
    };
    let resp = req
        .send()
        .map_err(|e| x_err(format!("X whoami failed: {e}")))?
        .error_for_status()
        .map_err(|e| x_err(format!("X whoami HTTP error: {e}")))?;
    resp.json::<Value>().map_err(|e| x_err(e.to_string()))
}

pub fn publish_post(
    text: &str,
    reply_to_id: Option<&str>,
    oauth1_json: Option<&str>,
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<Value> {
    let payload = build_post_payload(text, reply_to_id)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| x_err(e.to_string()))?;
    let req = match resolve_auth(oauth1_json, token_file, tokens_toml)? {
        XAuth::OAuth2(bearer) => client.post(TWEETS_URL).bearer_auth(bearer).json(&payload),
        XAuth::OAuth1(c) => client
            .post(TWEETS_URL)
            .header("Authorization", c.authorization_header("POST", TWEETS_URL)?)
            .json(&payload),
    };
    let resp = req
        .send()
        .map_err(|e| x_err(format!("X post failed: {e}")))?
        .error_for_status()
        .map_err(|e| x_err(format!("X post HTTP error: {e}")))?;
    resp.json::<Value>().map_err(|e| x_err(e.to_string()))
}
