//! Shared OAuth 2.0 localhost callback, PKCE, and token-cache helpers for social modules.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use url::Url;

use crate::file_helper::FileHelperError;
use crate::google::gmail::prepend_agent_attribution;

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const DEFAULT_TOKENS_TOML: &str = "~/gitland/vvasuki-git/sysconf/kunchikA/tokens.toml";
pub const DEFAULT_SOCIAL_DIR: &str = "~/gitland/vvasuki-git/sysconf/kunchikA/social";

fn oauth_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

pub fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}/{rest}");
        }
    }
    path.to_string()
}

pub fn default_tokens_toml() -> String {
    let env_val = std::env::var("KUNCHIKA_TOKENS_TOML").unwrap_or_default();
    let trimmed = env_val.trim();
    if !trimmed.is_empty() {
        expand_tilde(trimmed)
    } else {
        expand_tilde(DEFAULT_TOKENS_TOML)
    }
}

pub fn default_social_token_file(filename: &str, social_dir: Option<&str>) -> String {
    let base = social_dir
        .map(expand_tilde)
        .unwrap_or_else(|| expand_tilde(DEFAULT_SOCIAL_DIR));
    PathBuf::from(base)
        .join(filename)
        .to_string_lossy()
        .into_owned()
}

pub fn extract_toml_section_text(raw: &str, section: &str) -> String {
    let mut lines = Vec::new();
    let mut in_section = false;
    let prefix = format!("{section}.");
    for line in raw.split_inclusive('\n') {
        let stripped = line.trim();
        if stripped.starts_with('[') && !stripped.starts_with("[[") {
            let header = stripped[1..].split(']').next().unwrap_or("").trim();
            in_section = header == section || header.starts_with(&prefix);
        }
        if in_section {
            lines.push(line);
        }
    }
    lines.concat()
}

fn toml_to_json(val: &toml::Value) -> Value {
    match val {
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => Value::Number((*i).into()),
        toml::Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Datetime(dt) => Value::String(dt.to_string()),
        toml::Value::Array(arr) => Value::Array(arr.iter().map(toml_to_json).collect()),
        toml::Value::Table(tbl) => {
            let mut m = Map::new();
            for (k, v) in tbl {
                m.insert(k.clone(), toml_to_json(v));
            }
            Value::Object(m)
        }
    }
}

pub fn load_toml_section(section: &str, tokens_toml: Option<&str>) -> Map<String, Value> {
    let toml_path = tokens_toml
        .map(expand_tilde)
        .unwrap_or_else(default_tokens_toml);
    let Ok(raw) = std::fs::read_to_string(&toml_path) else {
        return Map::new();
    };
    let parsed: Option<toml::Value> = match toml::from_str(&raw) {
        Ok(v) => Some(v),
        Err(_) => {
            let snippet = extract_toml_section_text(&raw, section);
            if snippet.is_empty() {
                None
            } else {
                toml::from_str(&snippet).ok()
            }
        }
    };
    let Some(toml::Value::Table(root)) = parsed else {
        return Map::new();
    };
    match root.get(section) {
        Some(toml::Value::Table(tbl)) => {
            let mut m = Map::new();
            for (k, v) in tbl {
                m.insert(k.clone(), toml_to_json(v));
            }
            m
        }
        _ => Map::new(),
    }
}

pub fn load_json_cache(token_file: &str) -> Result<Option<Map<String, Value>>> {
    let expanded = expand_tilde(token_file);
    let path = Path::new(&expanded);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path)?;
    let val: Value = serde_json::from_str(&raw)
        .map_err(|e| oauth_err(format!("Invalid JSON in {expanded}: {e}")))?;
    Ok(val.as_object().cloned())
}

pub fn save_json_cache(token_file: &str, payload: &Map<String, Value>) -> Result<String> {
    let expanded = expand_tilde(token_file);
    let target = Path::new(&expanded);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&Value::Object(payload.clone()))
        .map_err(|e| oauth_err(e.to_string()))?
        + "\n";
    std::fs::write(target, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o600));
    }
    Ok(expanded)
}

pub fn generate_pkce_pair() -> (String, String) {
    let mut buf = [0u8; 48];
    rand::rng().fill_bytes(&mut buf);
    let verifier = URL_SAFE_NO_PAD.encode(buf);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

pub fn build_authorize_url(auth_endpoint: &str, params: &[(String, String)]) -> String {
    let mut url = Url::parse(auth_endpoint).unwrap_or_else(|_| Url::parse("https://example.com").unwrap());
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            if !v.is_empty() {
                pairs.append_pair(k, v);
            }
        }
    }
    url.to_string()
}

pub fn extract_code_from_input(code_or_url: &str, expected_state: Option<&str>) -> Result<String> {
    let cleaned = code_or_url.trim();
    if cleaned.is_empty() {
        return Err(oauth_err("Missing OAuth authorization code or redirect URL."));
    }
    if cleaned.contains("://") || cleaned.contains('?') {
        let parsed = Url::parse(cleaned)
            .or_else(|_| Url::parse(&format!("http://localhost/{cleaned}")))
            .map_err(|e| oauth_err(format!("Invalid redirect URL: {e}")))?;
        let params: BTreeMap<String, String> = parsed.query_pairs().into_owned().collect();
        if let Some(err) = params.get("error") {
            let desc = params.get("error_description").unwrap_or(err);
            return Err(oauth_err(format!("OAuth authorization error: {desc}")));
        }
        if let Some(exp) = expected_state {
            let got = params.get("state").map(String::as_str).unwrap_or("");
            if got != exp {
                return Err(oauth_err("CSRF state mismatch in OAuth redirect URL."));
            }
        }
        let code = params
            .get("code")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| oauth_err("No `code` parameter found in redirect URL."))?;
        return Ok(code.to_string());
    }
    Ok(cleaned.to_string())
}

pub fn run_localhost_oauth_callback(
    authorize_url: &str,
    redirect_uri: &str,
    expected_state: &str,
    timeout_seconds: u64,
    open_browser: bool,
) -> Result<String> {
    let parsed = Url::parse(redirect_uri)
        .map_err(|e| oauth_err(format!("Invalid redirect_uri {redirect_uri}: {e}")))?;
    let host = parsed.host_str().unwrap_or("127.0.0.1");
    let bind_host = if host == "localhost" { "127.0.0.1" } else { host };
    let port = parsed
        .port()
        .unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });
    let expected_path = if parsed.path().is_empty() {
        "/"
    } else {
        parsed.path()
    };

    let listener = TcpListener::bind((bind_host, port))
        .map_err(|e| oauth_err(format!("Failed binding {bind_host}:{port}: {e}")))?;
    listener
        .set_nonblocking(true)
        .map_err(FileHelperError::Io)?;

    println!("Authorize in browser: {authorize_url}");
    if open_browser {
        let _ = Command::new("xdg-open").arg(authorize_url).spawn();
    }

    let deadline = Instant::now() + Duration::from_secs(timeout_seconds);
    loop {
        if Instant::now() >= deadline {
            return Err(oauth_err(format!(
                "Timed out after {timeout_seconds}s waiting for OAuth callback on {redirect_uri}."
            )));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");
                let full = format!("http://localhost{target}");
                let req_url = Url::parse(&full).unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());
                if req_url.path() != expected_path {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let params: BTreeMap<String, String> = req_url.query_pairs().into_owned().collect();
                if let Some(err) = params.get("error") {
                    let desc = params.get("error_description").unwrap_or(err);
                    let body = format!("OAuth authorization error: {desc}");
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(oauth_err(desc.clone()));
                }
                let state = params.get("state").map(String::as_str).unwrap_or("");
                if state != expected_state {
                    let body = "CSRF state mismatch in OAuth callback.";
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(oauth_err(body));
                }
                if let Some(code) = params.get("code").filter(|c| !c.is_empty()) {
                    let body = "Authorization completed. You may close this browser tab.";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Ok(code.clone());
                }
                let body = "Missing authorization code in OAuth callback.";
                let resp = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                return Err(oauth_err(body));
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(FileHelperError::Io(e)),
        }
    }
}

pub fn read_text_with_attribution(
    body_file: &str,
    llm_name: Option<&str>,
    prompt: Option<&str>,
) -> Result<String> {
    let raw = if body_file == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        s
    } else {
        std::fs::read_to_string(body_file)?
    };
    if llm_name.is_some() || prompt.is_some() {
        prepend_agent_attribution(&raw, llm_name.unwrap_or(""), prompt.unwrap_or(""))
    } else {
        Ok(raw)
    }
}

pub fn random_urlsafe_state(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_and_extract_code() {
        let (v, c) = generate_pkce_pair();
        assert!(v.len() >= 43);
        assert!(!c.contains('='));
        assert_eq!(
            extract_code_from_input("http://localhost:8765/callback?code=AQT123&state=xyz", Some("xyz")).unwrap(),
            "AQT123"
        );
        assert_eq!(extract_code_from_input("AQTraw", None).unwrap(), "AQTraw");
    }
}
