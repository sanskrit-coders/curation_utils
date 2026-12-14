//! LinkedIn OAuth 2.0 + Posts API helper (`/rest/posts`).

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::file_helper::FileHelperError;
use crate::social::oauth::{
    build_authorize_url, default_social_token_file, extract_code_from_input, load_json_cache,
    load_toml_section, random_urlsafe_state, run_localhost_oauth_callback, save_json_cache,
};

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const AUTHORIZE_URL: &str = "https://www.linkedin.com/oauth/v2/authorization";
pub const TOKEN_URL: &str = "https://www.linkedin.com/oauth/v2/accessToken";
pub const USERINFO_URL: &str = "https://api.linkedin.com/v2/userinfo";
pub const POSTS_URL: &str = "https://api.linkedin.com/rest/posts";
pub const DEFAULT_REDIRECT_URI: &str = "http://localhost:18765/callback";
pub const DEFAULT_SCOPES: &[&str] = &["openid", "profile", "w_member_social"];
pub const DEFAULT_API_VERSION: &str = "202610";

fn li_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn default_token_file() -> String {
    default_social_token_file("linkedin_tokens.json", None)
}

pub fn resolve_app_credentials(
    client_id: Option<&str>,
    client_secret: Option<&str>,
    redirect_uri: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<(String, String, String)> {
    let section = load_toml_section("linkedin", tokens_toml);
    let resolved_id = client_id
        .or_else(|| section.get("client_id").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let resolved_secret = client_secret
        .or_else(|| section.get("client_secret").and_then(|v| v.as_str()))
        .or_else(|| section.get("gen").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let resolved_redirect = redirect_uri
        .or_else(|| section.get("redirect_uri").and_then(|v| v.as_str()))
        .unwrap_or(DEFAULT_REDIRECT_URI)
        .trim()
        .to_string();

    if resolved_id.is_empty() || resolved_secret.is_empty() {
        let mut missing = Vec::new();
        if resolved_id.is_empty() {
            missing.push("client_id");
        }
        if resolved_secret.is_empty() {
            missing.push("client_secret");
        }
        return Err(li_err(format!(
            "LinkedIn OAuth requires both `client_id` and `client_secret` (e.g. under `[linkedin]` in tokens.toml). Currently missing: {}",
            missing.join(", ")
        )));
    }
    Ok((resolved_id, resolved_secret, resolved_redirect))
}

pub fn fetch_userinfo(access_token: &str) -> Result<Map<String, Value>> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| li_err(e.to_string()))?;
    let resp = client
        .get(USERINFO_URL)
        .bearer_auth(access_token)
        .send()
        .map_err(|e| li_err(format!("LinkedIn userinfo failed: {e}")))?
        .error_for_status()
        .map_err(|e| li_err(format!("LinkedIn userinfo HTTP error: {e}")))?;
    let val: Value = resp.json().map_err(|e| li_err(e.to_string()))?;
    Ok(val.as_object().cloned().unwrap_or_default())
}

pub fn exchange_code(
    code_or_url: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
    redirect_uri: Option<&str>,
    scopes: &[&str],
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<Map<String, Value>> {
    let (cid, csec, redir) =
        resolve_app_credentials(client_id, client_secret, redirect_uri, tokens_toml)?;
    let code = extract_code_from_input(code_or_url, None)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| li_err(e.to_string()))?;
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", cid.as_str()),
            ("client_secret", csec.as_str()),
            ("redirect_uri", redir.as_str()),
        ])
        .send()
        .map_err(|e| li_err(format!("LinkedIn token request failed: {e}")))?
        .error_for_status()
        .map_err(|e| li_err(format!("LinkedIn token HTTP error: {e}")))?;
    let tok_data: Value = resp.json().map_err(|e| li_err(e.to_string()))?;
    let access_token = tok_data["access_token"]
        .as_str()
        .ok_or_else(|| li_err("LinkedIn token response missing access_token"))?
        .to_string();

    let profile = fetch_userinfo(&access_token)?;
    let expires_in = tok_data["expires_in"].as_i64().unwrap_or(5_184_000);
    let sub = profile.get("sub").and_then(|v| v.as_str()).unwrap_or("");
    let name = profile.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let scope_str = tok_data["scope"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| scopes.join(" "));

    let mut cached = Map::new();
    cached.insert("access_token".into(), Value::String(access_token));
    cached.insert("expires_at".into(), Value::Number((now_secs() + expires_in).into()));
    cached.insert(
        "refresh_token".into(),
        Value::String(
            tok_data["refresh_token"]
                .as_str()
                .unwrap_or("")
                .to_string(),
        ),
    );
    cached.insert("scope".into(), Value::String(scope_str));
    cached.insert("sub".into(), Value::String(sub.to_string()));
    cached.insert("name".into(), Value::String(name.to_string()));
    cached.insert(
        "author_urn".into(),
        Value::String(if sub.is_empty() {
            String::new()
        } else {
            format!("urn:li:person:{sub}")
        }),
    );

    let target = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    save_json_cache(&target, &cached)?;
    Ok(cached)
}

pub fn authorize_interactively(
    client_id: Option<&str>,
    client_secret: Option<&str>,
    redirect_uri: Option<&str>,
    scopes: &[&str],
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
    timeout_seconds: u64,
) -> Result<Map<String, Value>> {
    let (cid, csec, redir) =
        resolve_app_credentials(client_id, client_secret, redirect_uri, tokens_toml)?;
    let state = random_urlsafe_state(24);
    let params = vec![
        ("response_type".into(), "code".into()),
        ("client_id".into(), cid.clone()),
        ("redirect_uri".into(), redir.clone()),
        ("state".into(), state.clone()),
        ("scope".into(), scopes.join(" ")),
    ];
    let url = build_authorize_url(AUTHORIZE_URL, &params);
    let code = run_localhost_oauth_callback(&url, &redir, &state, timeout_seconds, true)?;
    exchange_code(
        &code,
        Some(&cid),
        Some(&csec),
        Some(&redir),
        scopes,
        token_file,
        tokens_toml,
    )
}

pub fn load_access_token(
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
    interactive: bool,
) -> Result<(String, String)> {
    let section = load_toml_section("linkedin", tokens_toml);
    let direct = section
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !direct.is_empty() {
        let mut sub = section
            .get("person_id")
            .or_else(|| section.get("sub"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if sub.is_empty() {
            let profile = fetch_userinfo(&direct)?;
            sub = profile
                .get("sub")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
        }
        return Ok((direct, format!("urn:li:person:{sub}")));
    }

    let tf = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    if let Some(cached) = load_json_cache(&tf)? {
        if let Some(tok) = cached.get("access_token").and_then(|v| v.as_str()) {
            let expires_at = cached.get("expires_at").and_then(|v| v.as_i64()).unwrap_or(0);
            if expires_at == 0 || expires_at > now_secs() + 60 {
                let mut author_urn = cached
                    .get("author_urn")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if author_urn.is_empty() {
                    let profile = fetch_userinfo(tok)?;
                    let sub = profile.get("sub").and_then(|v| v.as_str()).unwrap_or("");
                    author_urn = format!("urn:li:person:{sub}");
                }
                return Ok((tok.to_string(), author_urn));
            }
        }
    }

    if !interactive {
        return Err(li_err(
            "No valid LinkedIn access token cached. Run `python -m curation_utils.social.linkedin auth` first.",
        ));
    }
    let refreshed = authorize_interactively(
        None,
        None,
        None,
        DEFAULT_SCOPES,
        token_file,
        tokens_toml,
        180,
    )?;
    Ok((
        refreshed["access_token"].as_str().unwrap_or("").to_string(),
        refreshed["author_urn"].as_str().unwrap_or("").to_string(),
    ))
}

pub fn build_post_request(
    author_urn: &str,
    commentary: &str,
    visibility: &str,
    api_version: &str,
) -> Result<(BTreeMap<String, String>, Value)> {
    if !author_urn.starts_with("urn:li:") {
        return Err(li_err(format!(
            "Expected a LinkedIn URN like urn:li:person:<id>, got: {author_urn:?}"
        )));
    }
    if commentary.trim().is_empty() {
        return Err(li_err("LinkedIn post commentary must be non-empty."));
    }
    let mut headers = BTreeMap::new();
    headers.insert("X-Restli-Protocol-Version".into(), "2.0.0".into());
    headers.insert("Linkedin-Version".into(), api_version.to_string());
    headers.insert("Content-Type".into(), "application/json".into());

    let body = json!({
        "author": author_urn,
        "commentary": commentary,
        "visibility": visibility,
        "distribution": {
            "feedDistribution": "MAIN_FEED",
            "targetEntities": [],
            "thirdPartyDistributionChannels": [],
        },
        "lifecycleState": "PUBLISHED",
    });
    Ok((headers, body))
}

pub fn publish_post(
    access_token: &str,
    author_urn: &str,
    commentary: &str,
    visibility: &str,
    api_version: &str,
) -> Result<Map<String, Value>> {
    let (headers, body) = build_post_request(author_urn, commentary, visibility, api_version)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| li_err(e.to_string()))?;
    let mut req = client.post(POSTS_URL).bearer_auth(access_token).json(&body);
    for (k, v) in headers {
        req = req.header(&k, &v);
    }
    let resp = req
        .send()
        .map_err(|e| li_err(format!("LinkedIn post failed: {e}")))?
        .error_for_status()
        .map_err(|e| li_err(format!("LinkedIn post HTTP error: {e}")))?;
    let status = resp.status().as_u16();
    let post_id = resp
        .headers()
        .get("x-restli-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut out = Map::new();
    out.insert("status_code".into(), Value::Number(status.into()));
    out.insert("post_id".into(), Value::String(post_id));
    Ok(out)
}
