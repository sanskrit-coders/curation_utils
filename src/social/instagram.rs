//! Instagram API with Instagram Login OAuth + container publishing helper.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::file_helper::FileHelperError;
use crate::social::oauth::{
    build_authorize_url, default_social_token_file, load_json_cache, load_toml_section,
    random_urlsafe_state, run_localhost_oauth_callback, save_json_cache,
};

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const AUTHORIZE_URL: &str = "https://www.instagram.com/oauth/authorize";
pub const SHORT_TOKEN_URL: &str = "https://api.instagram.com/oauth/access_token";
pub const GRAPH_BASE: &str = "https://graph.instagram.com/v21.0";
pub const EXCHANGE_URL: &str = "https://graph.instagram.com/access_token";
pub const REFRESH_URL: &str = "https://graph.instagram.com/refresh_access_token";
pub const DEFAULT_REDIRECT_URI: &str = "https://localhost:18767/callback/";
pub const DEFAULT_SCOPES: &[&str] = &[
    "instagram_business_basic",
    "instagram_business_content_publish",
];

fn ig_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn default_token_file() -> String {
    default_social_token_file("instagram_tokens.json", None)
}

pub fn fetch_me(access_token: &str) -> Result<Map<String, Value>> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| ig_err(e.to_string()))?;
    let resp = client
        .get(format!("{GRAPH_BASE}/me"))
        .query(&[("fields", "id,username"), ("access_token", access_token)])
        .send()
        .map_err(|e| ig_err(format!("Instagram /me failed: {e}")))?
        .error_for_status()
        .map_err(|e| ig_err(format!("Instagram /me HTTP error: {e}")))?;
    let val: Value = resp.json().map_err(|e| ig_err(e.to_string()))?;
    Ok(val.as_object().cloned().unwrap_or_default())
}

pub fn authorize_with_code(
    code: &str,
    app_id: Option<&str>,
    app_secret: Option<&str>,
    redirect_uri: Option<&str>,
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<Map<String, Value>> {
    let section = load_toml_section("instagram", tokens_toml);
    let aid = app_id
        .or_else(|| section.get("app_id").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let asec = app_secret
        .or_else(|| section.get("app_secret").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let redir = redirect_uri
        .or_else(|| section.get("redirect_uri").and_then(|v| v.as_str()))
        .unwrap_or(DEFAULT_REDIRECT_URI)
        .trim()
        .to_string();
    if aid.is_empty() || asec.is_empty() {
        return Err(ig_err(
            "Instagram OAuth requires `app_id` and `app_secret` under `[instagram]` in tokens.toml.",
        ));
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| ig_err(e.to_string()))?;
    let short_data: Value = client
        .post(SHORT_TOKEN_URL)
        .form(&[
            ("client_id", aid.as_str()),
            ("client_secret", asec.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redir.as_str()),
            ("code", code.trim()),
        ])
        .send()
        .map_err(|e| ig_err(e.to_string()))?
        .error_for_status()
        .map_err(|e| ig_err(e.to_string()))?
        .json()
        .map_err(|e| ig_err(e.to_string()))?;

    let short_token = short_data["access_token"]
        .as_str()
        .ok_or_else(|| ig_err("Missing short-lived access_token"))?;

    let long_data: Value = client
        .get(EXCHANGE_URL)
        .query(&[
            ("grant_type", "ig_exchange_token"),
            ("client_secret", asec.as_str()),
            ("access_token", short_token),
        ])
        .send()
        .map_err(|e| ig_err(e.to_string()))?
        .error_for_status()
        .map_err(|e| ig_err(e.to_string()))?
        .json()
        .map_err(|e| ig_err(e.to_string()))?;

    let access_token = long_data["access_token"]
        .as_str()
        .ok_or_else(|| ig_err("Missing long-lived access_token"))?
        .to_string();
    let expires_in = long_data["expires_in"].as_i64().unwrap_or(5_184_000);

    let me = fetch_me(&access_token)?;
    let uid = me
        .get("id")
        .and_then(|v| v.as_str())
        .or_else(|| short_data["user_id"].as_str())
        .unwrap_or("")
        .to_string();
    let username = me
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut cached = Map::new();
    cached.insert("access_token".into(), Value::String(access_token));
    cached.insert("expires_at".into(), Value::Number((now_secs() + expires_in).into()));
    cached.insert("ig_user_id".into(), Value::String(uid));
    cached.insert("username".into(), Value::String(username));

    let tf = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    save_json_cache(&tf, &cached)?;
    Ok(cached)
}

pub fn authorize_interactively(
    app_id: Option<&str>,
    app_secret: Option<&str>,
    redirect_uri: Option<&str>,
    scopes: &[&str],
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
    timeout_seconds: u64,
) -> Result<Map<String, Value>> {
    let section = load_toml_section("instagram", tokens_toml);
    let aid = app_id
        .or_else(|| section.get("app_id").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let asec = app_secret
        .or_else(|| section.get("app_secret").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    let redir = redirect_uri
        .or_else(|| section.get("redirect_uri").and_then(|v| v.as_str()))
        .unwrap_or(DEFAULT_REDIRECT_URI)
        .trim()
        .to_string();
    if aid.is_empty() || asec.is_empty() {
        return Err(ig_err(
            "Instagram OAuth requires `app_id` and `app_secret` under `[instagram]` in tokens.toml.",
        ));
    }

    let state = random_urlsafe_state(24);
    let params = vec![
        ("enable_fb_login".into(), "0".into()),
        ("force_authentication".into(), "1".into()),
        ("client_id".into(), aid.clone()),
        ("redirect_uri".into(), redir.clone()),
        ("response_type".into(), "code".into()),
        ("scope".into(), scopes.join(",")),
        ("state".into(), state.clone()),
    ];
    let url = build_authorize_url(AUTHORIZE_URL, &params);
    if !redir.starts_with("http://") {
        return Err(ig_err(format!(
            "Meta requires HTTPS redirect URLs (or pass --redirect-uri http://localhost:... if allowed). Open this URL in browser, copy the `code` query param after redirect, and run `python -m curation_utils.social.instagram exchange --code <CODE>`:\n{url}"
        )));
    }
    let code = run_localhost_oauth_callback(&url, &redir, &state, timeout_seconds, true)?;
    authorize_with_code(
        &code,
        Some(&aid),
        Some(&asec),
        Some(&redir),
        token_file,
        tokens_toml,
    )
}

pub fn load_access_token(
    token_file: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<(String, String)> {
    let section = load_toml_section("instagram", tokens_toml);
    let direct = section
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !direct.is_empty() {
        let mut uid = section
            .get("user_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if uid.is_empty() {
            uid = fetch_me(&direct)?
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
        }
        return Ok((direct, uid));
    }

    let tf = token_file
        .map(str::to_string)
        .unwrap_or_else(default_token_file);
    if let Some(mut cached) = load_json_cache(&tf)? {
        if let Some(tok) = cached.get("access_token").and_then(|v| v.as_str()) {
            let mut access_token = tok.to_string();
            let expires_at = cached.get("expires_at").and_then(|v| v.as_i64()).unwrap_or(0);
            if expires_at > 0 && expires_at < now_secs() + 7 * 86400 {
                let client = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(20))
                    .build()
                    .map_err(|e| ig_err(e.to_string()))?;
                if let Ok(resp) = client
                    .get(REFRESH_URL)
                    .query(&[
                        ("grant_type", "ig_refresh_token"),
                        ("access_token", access_token.as_str()),
                    ])
                    .send()
                {
                    if let Ok(rdata) = resp.json::<Value>() {
                        if let Some(new_tok) = rdata["access_token"].as_str() {
                            access_token = new_tok.to_string();
                            let exp_in = rdata["expires_in"].as_i64().unwrap_or(5_184_000);
                            cached.insert("access_token".into(), Value::String(access_token.clone()));
                            cached.insert(
                                "expires_at".into(),
                                Value::Number((now_secs() + exp_in).into()),
                            );
                            save_json_cache(&tf, &cached)?;
                        }
                    }
                }
            }
            let uid = match cached.get("ig_user_id").and_then(|v| v.as_str()) {
                Some(u) if !u.is_empty() => u.to_string(),
                _ => fetch_me(&access_token)?
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            };
            return Ok((access_token, uid));
        }
    }

    Err(ig_err(
        "No valid Instagram access token configured. Add `app_id`/`app_secret` or `access_token` under `[instagram]` in tokens.toml.",
    ))
}

pub fn validate_media_params(image_url: Option<&str>, caption: &str) -> Result<BTreeMap<String, String>> {
    let clean_url = image_url.unwrap_or("").trim();
    if !clean_url.starts_with("https://") {
        return Err(ig_err(
            "Instagram feed publishing requires a publicly reachable https:// image_url.",
        ));
    }
    let mut params = BTreeMap::new();
    params.insert("image_url".into(), clean_url.to_string());
    if !caption.trim().is_empty() {
        params.insert("caption".into(), caption.trim().to_string());
    }
    Ok(params)
}

pub fn publish_photo(
    access_token: &str,
    ig_user_id: &str,
    image_url: &str,
    caption: &str,
    poll_timeout_seconds: u64,
) -> Result<Value> {
    let mut params = validate_media_params(Some(image_url), caption)?;
    params.insert("access_token".into(), access_token.to_string());
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| ig_err(e.to_string()))?;

    let created: Value = client
        .post(format!("{GRAPH_BASE}/{ig_user_id}/media"))
        .form(&params)
        .send()
        .map_err(|e| ig_err(e.to_string()))?
        .error_for_status()
        .map_err(|e| ig_err(e.to_string()))?
        .json()
        .map_err(|e| ig_err(e.to_string()))?;

    let creation_id = created["id"]
        .as_str()
        .ok_or_else(|| ig_err("Instagram media creation missing id"))?
        .to_string();

    let deadline = now_secs() + poll_timeout_seconds as i64;
    while now_secs() < deadline {
        let status_json: Value = client
            .get(format!("{GRAPH_BASE}/{creation_id}"))
            .query(&[("fields", "status_code"), ("access_token", access_token)])
            .send()
            .map_err(|e| ig_err(e.to_string()))?
            .error_for_status()
            .map_err(|e| ig_err(e.to_string()))?
            .json()
            .map_err(|e| ig_err(e.to_string()))?;
        let code = status_json["status_code"].as_str();
        if code.is_none() || code == Some("FINISHED") {
            break;
        }
        if matches!(code, Some("ERROR" | "EXPIRED")) {
            return Err(ig_err(format!("Instagram media container failed: status={code:?}")));
        }
        std::thread::sleep(Duration::from_secs(2));
    }

    let pub_json: Value = client
        .post(format!("{GRAPH_BASE}/{ig_user_id}/media_publish"))
        .form(&[
            ("creation_id", creation_id.as_str()),
            ("access_token", access_token),
        ])
        .send()
        .map_err(|e| ig_err(e.to_string()))?
        .error_for_status()
        .map_err(|e| ig_err(e.to_string()))?
        .json()
        .map_err(|e| ig_err(e.to_string()))?;
    Ok(pub_json)
}
