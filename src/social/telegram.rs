//! Telegram MTProto user client helper backed by `grammers-client`, `grammers-session`, and `qrcode`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use grammers_client::media::Media;
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer;
use grammers_client::client::PasswordToken;
use grammers_client::{Client, SignInError};
use grammers_mtsender::{InvocationError, SenderPool, SenderPoolHandle};
use grammers_session::storages::SqliteSession;
use grammers_session::types::PeerRef;
use grammers_session::Session;
use grammers_tl_types as tl;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::io::AsyncWriteExt;

use crate::file_helper::FileHelperError;
use crate::social::oauth::{default_social_token_file, expand_tilde, load_toml_section};

pub type Result<T> = std::result::Result<T, FileHelperError>;

fn tg_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

pub fn default_session_file() -> String {
    default_social_token_file("telegram.session", None)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramCredentials {
    pub api_id: i32,
    pub api_hash: String,
    pub phone: String,
    pub session_file: String,
    pub session_string: String,
}

fn pick_section_credential(
    section: &Map<String, Value>,
    exact_keys: &[&str],
    suffix: &str,
) -> String {
    for k in exact_keys {
        if let Some(v) = section.get(*k) {
            let s = match v {
                Value::String(st) => st.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            if !s.is_empty() {
                return s;
            }
        }
    }
    let mut matches = Vec::new();
    for (k, v) in section {
        if k.ends_with(suffix) {
            let s = match v {
                Value::String(st) => st.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            if !s.is_empty() {
                matches.push(s);
            }
        }
    }
    if matches.len() == 1 {
        matches.remove(0)
    } else {
        String::new()
    }
}

pub fn resolve_credentials(
    api_id: Option<&str>,
    api_hash: Option<&str>,
    phone: Option<&str>,
    session_file: Option<&str>,
    session_string: Option<&str>,
    tokens_toml: Option<&str>,
) -> Result<TelegramCredentials> {
    let section = load_toml_section("telegram", tokens_toml);
    let raw_id = api_id
        .map(str::to_string)
        .unwrap_or_else(|| {
            let from_sec = pick_section_credential(&section, &["api_id", "bhaTa_api_id"], "_api_id");
            if !from_sec.is_empty() {
                from_sec
            } else {
                std::env::var("TELEGRAM_API_ID").unwrap_or_default()
            }
        });
    let raw_hash = api_hash
        .map(str::to_string)
        .unwrap_or_else(|| {
            let from_sec =
                pick_section_credential(&section, &["api_hash", "bhaTa_api_hash"], "_api_hash");
            if !from_sec.is_empty() {
                from_sec
            } else {
                std::env::var("TELEGRAM_API_HASH").unwrap_or_default()
            }
        })
        .trim()
        .to_string();

    let raw_phone = phone
        .or_else(|| section.get("phone").and_then(|v| v.as_str()))
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("TELEGRAM_PHONE").unwrap_or_default())
        .trim()
        .to_string();

    let raw_session_str = session_string
        .or_else(|| section.get("session_string").and_then(|v| v.as_str()))
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("TELEGRAM_SESSION_STRING").unwrap_or_default())
        .trim()
        .to_string();

    let resolved_session = expand_tilde(
        session_file
            .or_else(|| section.get("session_file").and_then(|v| v.as_str()))
            .unwrap_or(&default_session_file()),
    );

    let id_str = raw_id.trim().to_string();
    if id_str.is_empty() || raw_hash.is_empty() {
        let bot_note = if section.get("botfather_http").is_some() {
            " Note: `[telegram].botfather_http` is a Bot API token and cannot read personal chats or subscribed channels."
        } else {
            ""
        };
        let mut missing = Vec::new();
        if id_str.is_empty() {
            missing.push("api_id");
        }
        if raw_hash.is_empty() {
            missing.push("api_hash");
        }
        return Err(tg_err(format!(
            "Telegram MTProto access requires `api_id` and `api_hash` under `[telegram]` in tokens.toml (create one at https://my.telegram.org -> API development tools, or set TELEGRAM_API_ID / TELEGRAM_API_HASH). Currently missing: {}.{bot_note}",
            missing.join(", ")
        )));
    }
    let parsed_id: i32 = id_str
        .parse()
        .map_err(|_| tg_err(format!("Telegram `api_id` must be an integer, got: {raw_id:?}")))?;

    Ok(TelegramCredentials {
        api_id: parsed_id,
        api_hash: raw_hash,
        phone: raw_phone,
        session_file: resolved_session,
        session_string: raw_session_str,
    })
}

pub fn parse_date_bound(value: Option<&str>, end_of_day: bool) -> Result<Option<DateTime<Utc>>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.contains('T') || cleaned.contains(' ') {
        if let Ok(dt) = DateTime::parse_from_rfc3339(cleaned) {
            return Ok(Some(dt.with_timezone(&Utc)));
        }
        if let Ok(ndt) = NaiveDateTime::parse_from_str(cleaned, "%Y-%m-%dT%H:%M:%S")
            .or_else(|_| NaiveDateTime::parse_from_str(cleaned, "%Y-%m-%d %H:%M:%S"))
        {
            return Ok(Some(ndt.and_utc()));
        }
        if let Ok(dt) = DateTime::parse_from_str(cleaned, "%Y-%m-%dT%H:%M:%S%z") {
            return Ok(Some(dt.with_timezone(&Utc)));
        }
        return Err(tg_err(format!(
            "Expected ISO date/datetime (e.g. 2026-12-01), got: {raw:?}"
        )));
    }
    let d = NaiveDate::parse_from_str(cleaned, "%Y-%m-%d").map_err(|_| {
        tg_err(format!(
            "Expected ISO date/datetime (e.g. 2026-12-01), got: {raw:?}"
        ))
    })?;
    let t = if end_of_day {
        NaiveTime::from_hms_micro_opt(23, 59, 59, 999_999).unwrap()
    } else {
        NaiveTime::from_hms_opt(0, 0, 0).unwrap()
    };
    Ok(Some(NaiveDateTime::new(d, t).and_utc()))
}

pub fn load_sync_state(state_file: &Path) -> Result<Map<String, Value>> {
    let expanded = expand_tilde(&state_file.to_string_lossy());
    let path = Path::new(&expanded);
    if !path.exists() {
        let mut m = Map::new();
        m.insert("chats".into(), Value::Object(Map::new()));
        return Ok(m);
    }
    let raw = std::fs::read_to_string(path)?;
    let val: Value = serde_json::from_str(&raw).unwrap_or_else(|_| Value::Object(Map::new()));
    let mut map = val.as_object().cloned().unwrap_or_default();
    if !map.get("chats").is_some_and(|v| v.is_object()) {
        map.insert("chats".into(), Value::Object(Map::new()));
    }
    Ok(map)
}

pub fn save_sync_state(state_file: &Path, state: &Map<String, Value>) -> Result<PathBuf> {
    let expanded = expand_tilde(&state_file.to_string_lossy());
    let path = PathBuf::from(&expanded);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        "{}.{}.tmp",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("state"),
        std::process::id()
    ));
    let text = serde_json::to_string_pretty(&Value::Object(state.clone()))
        .map_err(|e| tg_err(e.to_string()))?
        + "\n";
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn resolve_chat_state_entry(
    state: &Map<String, Value>,
    chat_keys: &[String],
) -> (String, Map<String, Value>) {
    if let Some(chats) = state.get("chats").and_then(|v| v.as_object()) {
        for k in chat_keys {
            if !k.is_empty() {
                if let Some(entry) = chats.get(k).and_then(|v| v.as_object()) {
                    return (k.clone(), entry.clone());
                }
            }
        }
    }
    let primary = chat_keys
        .iter()
        .find(|k| !k.is_empty())
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    (primary, Map::new())
}

pub fn update_sync_state_from_records(
    state_file: &Path,
    chat_keys: &[String],
    records: &[Map<String, Value>],
    title: &str,
) -> Result<Map<String, Value>> {
    let mut state = load_sync_state(state_file)?;
    let (key, mut entry) = resolve_chat_state_entry(&state, chat_keys);
    let prev_id = entry
        .get("last_message_id")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let prev_date = entry
        .get("last_message_date")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut failed_ids: Vec<i64> = records
        .iter()
        .filter(|r| r.get("status").and_then(|v| v.as_str()) == Some("empty_or_failed"))
        .filter_map(|r| r.get("id").and_then(|v| v.as_i64()))
        .collect();
    failed_ids.sort();
    failed_ids.dedup();
    let earliest_failed = failed_ids.first().copied();

    let mut best_id = prev_id;
    let mut best_date = prev_date;
    for r in records {
        let Some(rid) = r.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        if earliest_failed.is_some_and(|ef| rid >= ef) {
            continue;
        }
        if r.get("status").and_then(|v| v.as_str()) == Some("empty_or_failed") {
            continue;
        }
        if rid > best_id {
            best_id = rid;
            if let Some(d) = r.get("date").and_then(|v| v.as_str()) {
                if !d.is_empty() {
                    best_date = d.to_string();
                }
            }
        }
    }

    entry.insert("last_message_id".into(), Value::Number(best_id.into()));
    entry.insert("last_message_date".into(), Value::String(best_date));
    entry.insert("updated_at".into(), Value::String(Utc::now().to_rfc3339()));
    if !title.is_empty() {
        entry.insert("title".into(), Value::String(title.to_string()));
    }
    if !failed_ids.is_empty() {
        entry.insert(
            "failed_ids".into(),
            Value::Array(failed_ids.into_iter().map(|i| Value::Number(i.into())).collect()),
        );
    } else {
        entry.remove("failed_ids");
    }

    let chats = state
        .entry("chats".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(ref mut chats_map) = chats {
        chats_map.insert(key, Value::Object(entry.clone()));
    }
    save_sync_state(state_file, &state)?;
    Ok(entry)
}

pub fn sanitize_filename(name: Option<&str>, fallback_stem: &str) -> String {
    let raw = name.unwrap_or("").trim().replace('\0', "");
    let normalized = raw.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or("").trim();
    if base.is_empty() || base == "." || base == ".." {
        return fallback_stem.to_string();
    }
    let re = regex::Regex::new(r#"[<>:"|?*\x00-\x1f]+"#).unwrap();
    let cleaned = re.replace_all(base, "_").trim().to_string();
    if cleaned.is_empty() {
        fallback_stem.to_string()
    } else {
        cleaned
    }
}

pub fn is_pdf_document(doc_info: Option<&Map<String, Value>>) -> bool {
    let Some(doc) = doc_info else {
        return false;
    };
    let mime = doc
        .get("mime_type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let fname = doc
        .get("filename")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let ext = doc
        .get("ext")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    mime == "application/pdf" || fname.ends_with(".pdf") || ext == ".pdf"
}

pub fn matches_extension_filter(
    doc_info: Option<&Map<String, Value>>,
    pdfs_only: bool,
    extensions: &[String],
) -> bool {
    let Some(doc) = doc_info else {
        return false;
    };
    if pdfs_only {
        return is_pdf_document(Some(doc));
    }
    let norm_exts: Vec<String> = extensions
        .iter()
        .map(|e| e.trim().to_lowercase())
        .filter(|e| !e.is_empty())
        .map(|e| if e.starts_with('.') { e } else { format!(".{e}") })
        .collect();
    if norm_exts.is_empty() {
        return true;
    }
    let fname = doc
        .get("filename")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    let ext = doc
        .get("ext")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    norm_exts.iter().any(|e| ext == *e || fname.ends_with(e))
}

pub fn plan_download_path(
    out_dir: &Path,
    filename: &str,
    msg_id: i64,
    expected_size: u64,
) -> (PathBuf, bool) {
    let safe_name = sanitize_filename(Some(filename), &format!("msg_{msg_id}"));
    let candidate = out_dir.join(&safe_name);
    if candidate.exists() {
        if expected_size > 0
            && std::fs::metadata(&candidate)
                .map(|m| m.len() == expected_size)
                .unwrap_or(false)
        {
            return (candidate, true);
        }
        let stem = candidate
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let suffix = candidate
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| format!(".{s}"))
            .unwrap_or_default();
        let disambiguated = out_dir.join(format!("{stem}__{msg_id}{suffix}"));
        if disambiguated.exists()
            && expected_size > 0
            && std::fs::metadata(&disambiguated)
                .map(|m| m.len() == expected_size)
                .unwrap_or(false)
        {
            return (disambiguated, true);
        }
        return (disambiguated, false);
    }
    (candidate, false)
}

pub fn select_dialog_match(dialogs: &[Map<String, Value>], query: &str) -> Result<Map<String, Value>> {
    let q = query.trim();
    if q.is_empty() {
        return Err(tg_err("Chat query must be non-empty."));
    }
    let q_lower = q.to_lowercase();
    let q_user = q_lower.strip_prefix('@').unwrap_or(&q_lower);

    if let Ok(target_id) = q.parse::<i64>() {
        for d in dialogs {
            if d.get("id").and_then(|v| v.as_i64()) == Some(target_id) {
                return Ok(d.clone());
            }
        }
    }

    let user_exact: Vec<&Map<String, Value>> = dialogs
        .iter()
        .filter(|d| {
            d.get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase()
                == q_user
        })
        .collect();
    if user_exact.len() == 1 {
        return Ok(user_exact[0].clone());
    }

    let title_exact: Vec<&Map<String, Value>> = dialogs
        .iter()
        .filter(|d| {
            d.get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase()
                == q_lower
        })
        .collect();
    if title_exact.len() == 1 {
        return Ok(title_exact[0].clone());
    }

    let sub_matches: Vec<&Map<String, Value>> = dialogs
        .iter()
        .filter(|d| {
            let t = d
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let u = d
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            t.contains(&q_lower) || u.contains(q_user)
        })
        .collect();
    if sub_matches.len() == 1 {
        return Ok(sub_matches[0].clone());
    }
    if sub_matches.len() > 1 {
        let preview = sub_matches
            .iter()
            .take(10)
            .map(|m| {
                format!(
                    "{} (id={}, @{})",
                    m.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                    m.get("id").and_then(|v| v.as_i64()).unwrap_or(0),
                    m.get("username")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("-")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        return Err(tg_err(format!(
            "Ambiguous chat {query:?}; multiple dialogs matched: {preview}"
        )));
    }
    Err(tg_err(format!(
        "Could not find any Telegram dialog matching {query:?}."
    )))
}

pub fn format_size(size_bytes: u64) -> String {
    if size_bytes >= 1024 * 1024 {
        format!("{:.1} MiB", size_bytes as f64 / (1024.0 * 1024.0))
    } else if size_bytes >= 1024 {
        format!("{:.1} KiB", size_bytes as f64 / 1024.0)
    } else {
        format!("{size_bytes} B")
    }
}

/// Resolve the SQLite session file for grammers without overwriting a Telethon `.session` file.
fn grammers_session_path(session_file: &str) -> PathBuf {
    let p = PathBuf::from(expand_tilde(session_file));
    // If the given path already has Telethon's `sessions` table or ends in `.session`,
    // keep a dedicated `.grammers.session` file alongside it unless it's already a grammers DB.
    if p.exists() {
        if let Ok(bytes) = std::fs::read(&p) {
            if bytes.windows(8).any(|w| w == b"sessions") && !bytes.windows(7).any(|w| w == b"dc_home") {
                return p.with_extension("grammers.session");
            }
        }
    }
    p
}

fn chmod_0600(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

async fn connect_client_with_session(
    creds: &TelegramCredentials,
) -> Result<(Client, Arc<SqliteSession>, SenderPoolHandle, PathBuf)> {
    let sess_path = grammers_session_path(&creds.session_file);
    if let Some(parent) = sess_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let session = Arc::new(
        SqliteSession::open(&sess_path)
            .await
            .map_err(|e| tg_err(format!("Failed opening Telegram session {}: {e}", sess_path.display())))?,
    );
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::clone(&session), creds.api_id);
    let thin_handle = handle.thin.clone();
    let client = Client::new(handle);
    tokio::spawn(runner.run());
    Ok((client, session, thin_handle, sess_path))
}

async fn connect_client(creds: &TelegramCredentials) -> Result<(Client, PathBuf)> {
    let (client, _, _, sess_path) = connect_client_with_session(creds).await?;
    Ok((client, sess_path))
}

fn peer_kind_str(peer: &Peer) -> &'static str {
    match peer {
        Peer::Channel(_) => "channel",
        Peer::Group(g) => {
            if g.is_megagroup() {
                "supergroup"
            } else {
                "group"
            }
        }
        Peer::User(_) => "user",
        Peer::Community(_) => "community",
    }
}

async fn resolve_peer_ref(client: &Client, chat: &str) -> Result<(PeerRef, String, Vec<String>)> {
    let raw = chat.trim();
    if raw.is_empty() {
        return Err(tg_err("Missing `--chat` target."));
    }
    let handle_part = raw
        .strip_prefix('@')
        .or_else(|| raw.split("t.me/").nth(1).map(|s| s.split('/').next().unwrap_or("")));
    if let Some(uname) = handle_part {
        if !uname.is_empty() && !uname.starts_with('+') {
            if let Some(peer) = client
                .resolve_username(uname)
                .await
                .map_err(|e| tg_err(format!("resolve_username({uname}) failed: {e}")))?
            {
                let id_str = peer.id().bot_api_dialog_id().unwrap_or(0).to_string();
                let title = peer.name().unwrap_or(raw).to_string();
                let pref = peer
                    .to_ref()
                    .await
                    .map_err(|e| tg_err(e.to_string()))?
                    .ok_or_else(|| tg_err("PeerRef unavailable"))?;
                return Ok((pref, title.clone(), vec![id_str, raw.to_string()]));
            }
        }
    }

    let numeric_target = raw.parse::<i64>().ok();
    let mut dialogs = client.iter_dialogs();
    let mut rows = Vec::new();
    let mut refs: BTreeMap<i64, (PeerRef, String)> = BTreeMap::new();
    while let Some(d) = dialogs
        .next()
        .await
        .map_err(|e| tg_err(format!("iter_dialogs failed: {e}")))?
    {
        let peer = d.peer();
        let did = peer.id().bot_api_dialog_id().unwrap_or(0);
        let bare = peer.id().bare_id().unwrap_or(0);
        let title = peer.name().unwrap_or("").to_string();
        if let Some(target) = numeric_target {
            if did == target || bare == target {
                if let Ok(Some(pref)) = peer.to_ref().await {
                    return Ok((
                        pref,
                        title,
                        vec![did.to_string(), bare.to_string(), raw.to_string()],
                    ));
                }
            }
        }
        if let Ok(Some(pref)) = peer.to_ref().await {
            refs.insert(did, (pref, title.clone()));
        }
        let mut m = Map::new();
        m.insert("id".into(), Value::Number(did.into()));
        m.insert("title".into(), Value::String(title));
        m.insert(
            "username".into(),
            Value::String(peer.username().unwrap_or("").to_string()),
        );
        m.insert("kind".into(), Value::String(peer_kind_str(peer).into()));
        rows.push(m);
    }

    let matched = select_dialog_match(&rows, raw)?;
    let mid = matched["id"].as_i64().unwrap_or(0);
    let (pref, title) = refs
        .remove(&mid)
        .ok_or_else(|| tg_err(format!("Matched dialog {mid} has no PeerRef")))?;
    Ok((pref, title, vec![mid.to_string(), raw.to_string()]))
}

fn prompt_line(prompt_text: &str) -> Result<String> {
    use std::io::{BufRead, Write};
    print!("{prompt_text}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

async fn complete_qr_2fa(client: &Client) -> Result<()> {
    let pw_raw: tl::types::account::Password = client
        .invoke(&tl::functions::account::GetPassword {})
        .await
        .map_err(|e| tg_err(format!("GetPassword failed: {e}")))?
        .into();
    let pw_tok = PasswordToken::new(pw_raw);
    let pw = prompt_line("Telegram 2FA password: ")?;
    client
        .check_password(pw_tok, pw.trim())
        .await
        .map_err(|e| tg_err(format!("2FA check_password failed: {e}")))?;
    Ok(())
}

pub fn auth_sync(
    creds: &TelegramCredentials,
    use_qr: bool,
    timeout_seconds: u64,
) -> Result<Map<String, Value>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, session, pool_handle, sess_path) = connect_client_with_session(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            if use_qr {
                let deadline = std::time::Instant::now() + Duration::from_secs(timeout_seconds);
                loop {
                    let res = match client
                        .invoke(&tl::functions::auth::ExportLoginToken {
                            api_id: creds.api_id,
                            api_hash: creds.api_hash.clone(),
                            except_ids: vec![],
                        })
                        .await
                    {
                        Ok(r) => r,
                        Err(InvocationError::Rpc(ref err)) if err.code == 303 => {
                            if let Some(new_dc) = err.value.map(|v| v as i32) {
                                let old_dc = session.home_dc_id().unwrap_or(2);
                                pool_handle.disconnect_from_dc(old_dc);
                                session
                                    .set_home_dc_id(new_dc)
                                    .await
                                    .map_err(|e| tg_err(format!("set_home_dc_id({new_dc}) failed: {e}")))?;
                                continue;
                            }
                            return Err(tg_err(format!("ExportLoginToken failed: {err:?}")));
                        }
                        Err(InvocationError::Rpc(ref err)) if err.name == "SESSION_PASSWORD_NEEDED" => {
                            complete_qr_2fa(&client).await?;
                            break;
                        }
                        Err(e) => return Err(tg_err(format!("ExportLoginToken failed: {e}"))),
                    };
                    match res {
                        tl::enums::auth::LoginToken::Token(tok) => {
                            let url = format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(&tok.token));
                            println!("Scan this Telegram QR (Settings -> Devices -> Link Desktop Device):\n{url}");
                            if let Ok(code) = QrCode::new(&url) {
                                let ascii = code
                                    .render::<char>()
                                    .quiet_zone(true)
                                    .module_dimensions(2, 1)
                                    .build();
                                println!("{ascii}");
                            }
                            if std::time::Instant::now() >= deadline {
                                return Err(tg_err(format!("Telegram QR login timed out after {timeout_seconds}s")));
                            }
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                        tl::enums::auth::LoginToken::MigrateTo(mig) => {
                            let old_dc = session.home_dc_id().unwrap_or(2);
                            pool_handle.disconnect_from_dc(old_dc);
                            session
                                .set_home_dc_id(mig.dc_id)
                                .await
                                .map_err(|e| tg_err(format!("set_home_dc_id({}) failed: {e}", mig.dc_id)))?;
                            match client
                                .invoke(&tl::functions::auth::ImportLoginToken {
                                    token: mig.token,
                                })
                                .await
                            {
                                Ok(tl::enums::auth::LoginToken::Success(_)) => break,
                                Ok(_) => continue,
                                Err(InvocationError::Rpc(ref err))
                                    if err.name == "AUTH_TOKEN_EXPIRED" =>
                                {
                                    continue;
                                }
                                Err(InvocationError::Rpc(ref err))
                                    if err.name == "SESSION_PASSWORD_NEEDED" =>
                                {
                                    complete_qr_2fa(&client).await?;
                                    break;
                                }
                                Err(e) => return Err(tg_err(format!("ImportLoginToken failed: {e}"))),
                            }
                        }
                        tl::enums::auth::LoginToken::Success(_) => break,
                    }
                }
            } else {
                let phone = if !creds.phone.is_empty() {
                    creds.phone.clone()
                } else {
                    prompt_line("Telegram phone (e.g. +91...): ")?
                };
                let token = client
                    .request_login_code(&phone, &creds.api_hash)
                    .await
                    .map_err(|e| tg_err(format!("request_login_code failed: {e}")))?;
                let code = prompt_line("Telegram login code: ")?;
                match client.sign_in(&token, &code).await {
                    Ok(_) => {}
                    Err(SignInError::PasswordRequired(pw_tok)) => {
                        let pw = prompt_line("Telegram 2FA password: ")?;
                        client
                            .check_password(pw_tok, pw.trim())
                            .await
                            .map_err(|e| tg_err(format!("2FA check_password failed: {e}")))?;
                    }
                    Err(e) => return Err(tg_err(format!("sign_in failed: {e}"))),
                }
            }
        }
        let me = client
            .get_me()
            .await
            .map_err(|e| tg_err(format!("get_me failed: {e}")))?;
        chmod_0600(&sess_path);
        let mut out = Map::new();
        out.insert("id".into(), Value::Number(me.id().bare_id().unwrap_or(0).into()));
        out.insert(
            "username".into(),
            Value::String(me.username().unwrap_or("").to_string()),
        );
        out.insert(
            "first_name".into(),
            Value::String(me.first_name().unwrap_or("").to_string()),
        );
        out.insert(
            "last_name".into(),
            Value::String(me.last_name().unwrap_or("").to_string()),
        );
        out.insert(
            "phone".into(),
            Value::String(me.phone().unwrap_or("").to_string()),
        );
        Ok(out)
    })
}

pub fn whoami_sync(creds: &TelegramCredentials) -> Result<Map<String, Value>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }
        let me = client
            .get_me()
            .await
            .map_err(|e| tg_err(format!("get_me failed: {e}")))?;
        let mut out = Map::new();
        out.insert("id".into(), Value::Number(me.id().bare_id().unwrap_or(0).into()));
        out.insert(
            "username".into(),
            Value::String(me.username().unwrap_or("").to_string()),
        );
        out.insert(
            "first_name".into(),
            Value::String(me.first_name().unwrap_or("").to_string()),
        );
        out.insert(
            "last_name".into(),
            Value::String(me.last_name().unwrap_or("").to_string()),
        );
        out.insert(
            "phone".into(),
            Value::String(me.phone().unwrap_or("").to_string()),
        );
        Ok(out)
    })
}

pub fn list_dialogs_sync(
    creds: &TelegramCredentials,
    query: Option<&str>,
    channels_only: bool,
    limit: usize,
) -> Result<Vec<Map<String, Value>>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }
        let q_lower = query.unwrap_or("").trim().to_lowercase();
        let mut results = Vec::new();
        let mut dialogs = client.iter_dialogs();
        while let Some(d) = dialogs
            .next()
            .await
            .map_err(|e| tg_err(format!("iter_dialogs failed: {e}")))?
        {
            let peer = d.peer();
            let kind = peer_kind_str(peer);
            if channels_only && kind != "channel" {
                continue;
            }
            let title = peer.name().unwrap_or("").to_string();
            let uname = peer.username().unwrap_or("").to_string();
            if !q_lower.is_empty()
                && !title.to_lowercase().contains(&q_lower)
                && !uname.to_lowercase().contains(&q_lower)
            {
                continue;
            }
            let unread = match &d.raw {
                tl::enums::Dialog::Dialog(raw) => raw.unread_count,
                _ => 0,
            };
            let last_msg_date = d
                .last_message
                .as_ref()
                .and_then(|m| DateTime::<Utc>::from_timestamp(m.date().as_second(), 0))
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();
            let (phone, is_bot, deleted) = match peer {
                Peer::User(u) => (
                    u.phone().unwrap_or("").to_string(),
                    u.is_bot(),
                    u.deleted(),
                ),
                _ => (String::new(), false, false),
            };
            let mut rec = Map::new();
            rec.insert("id".into(), Value::Number(peer.id().bot_api_dialog_id().unwrap_or(0).into()));
            rec.insert("title".into(), Value::String(title));
            rec.insert("username".into(), Value::String(uname));
            rec.insert("kind".into(), Value::String(kind.into()));
            rec.insert("unread_count".into(), Value::Number(unread.into()));
            rec.insert("phone".into(), Value::String(phone));
            rec.insert("is_bot".into(), Value::Bool(is_bot));
            rec.insert("deleted".into(), Value::Bool(deleted));
            rec.insert("last_message_date".into(), Value::String(last_msg_date));
            results.push(rec);
            if limit > 0 && results.len() >= limit {
                break;
            }
        }
        Ok(results)
    })
}

pub fn audit_user_dms_sync(
    creds: &TelegramCredentials,
    min_msgs: usize,
    sample_limit: usize,
    max_dialogs: usize,
    only_named: bool,
) -> Result<Vec<Map<String, Value>>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }

        struct Candidate {
            id: i64,
            title: String,
            username: String,
            phone: String,
            last_message_date: String,
            peer_ref: PeerRef,
        }

        let mut candidates = Vec::new();
        let mut dialogs = client.iter_dialogs();
        while let Some(d) = dialogs
            .next()
            .await
            .map_err(|e| tg_err(format!("iter_dialogs failed: {e}")))?
        {
            let peer = d.peer();
            let Peer::User(u) = peer else {
                continue;
            };
            if u.is_self() || u.is_bot() || u.deleted() || d.last_message.is_none() {
                continue;
            }
            let title = peer.name().unwrap_or("").trim().to_string();
            let uname = peer.username().unwrap_or("").trim().to_string();
            if only_named && title.is_empty() && uname.is_empty() {
                continue;
            }
            let Some(peer_ref) = peer.to_ref().await.ok().flatten() else {
                continue;
            };
            let last_message_date = d
                .last_message
                .as_ref()
                .and_then(|m| DateTime::<Utc>::from_timestamp(m.date().as_second(), 0))
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();
            candidates.push(Candidate {
                id: peer.id().bot_api_dialog_id().unwrap_or(0),
                title,
                username: uname,
                phone: u.phone().unwrap_or("").to_string(),
                last_message_date,
                peer_ref,
            });
            if max_dialogs > 0 && candidates.len() >= max_dialogs {
                break;
            }
        }

        let mut results = Vec::new();
        let lim = sample_limit.min(100);
        for (idx, c) in candidates.into_iter().enumerate() {
            if idx > 0 {
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            let mut iter = client.iter_messages(c.peer_ref);
            let mut msgs = Vec::new();
            let mut me_sampled = 0usize;
            let mut peer_sampled = 0usize;
            let total = if lim > 0 {
                iter = iter.limit(lim);
                while let Some(msg) = iter
                    .next()
                    .await
                    .map_err(|e| tg_err(format!("iter_messages({}) failed: {e}", c.id)))?
                {
                    let ts = msg.date().as_second();
                    let dt = DateTime::<Utc>::from_timestamp(ts, 0)
                        .unwrap_or_else(Utc::now)
                        .to_rfc3339();
                    let out = msg.outgoing();
                    if out {
                        me_sampled += 1;
                    } else {
                        peer_sampled += 1;
                    }
                    let mut mrec = Map::new();
                    mrec.insert("id".into(), Value::Number(msg.id().into()));
                    mrec.insert("date".into(), Value::String(dt));
                    mrec.insert("outgoing".into(), Value::Bool(out));
                    mrec.insert("text".into(), Value::String(msg.text().to_string()));
                    mrec.insert(
                        "has_document".into(),
                        Value::Bool(matches!(msg.media(), Some(Media::Document(_)))),
                    );
                    msgs.push(Value::Object(mrec));
                }
                iter.total().await.unwrap_or(msgs.len())
            } else {
                iter.total().await.unwrap_or(0)
            };
            if total < min_msgs {
                continue;
            }
            let mut rec = Map::new();
            rec.insert("id".into(), Value::Number(c.id.into()));
            rec.insert("title".into(), Value::String(c.title));
            rec.insert("username".into(), Value::String(c.username));
            rec.insert("phone".into(), Value::String(c.phone));
            rec.insert("total_msgs".into(), Value::Number((total as u64).into()));
            rec.insert("last_message_date".into(), Value::String(c.last_message_date));
            rec.insert("me_sampled".into(), Value::Number((me_sampled as u64).into()));
            rec.insert("peer_sampled".into(), Value::Number((peer_sampled as u64).into()));
            rec.insert("messages".into(), Value::Array(msgs));
            results.push(rec);
        }
        results.sort_by(|a, b| {
            let ta = a.get("total_msgs").and_then(|v| v.as_u64()).unwrap_or(0);
            let tb = b.get("total_msgs").and_then(|v| v.as_u64()).unwrap_or(0);
            tb.cmp(&ta)
        });
        Ok(results)
    })
}

fn extract_media_doc_info(msg_id: i32, media: Option<&Media>) -> Option<Map<String, Value>> {
    let Media::Document(doc) = media? else {
        return None;
    };
    let mut filename = doc.name().unwrap_or("").to_string();
    let mime_type = doc.mime_type().unwrap_or("").trim().to_lowercase();
    let size_bytes = doc.size().unwrap_or(0) as u64;
    let mut ext = filename
        .rsplit_once('.')
        .map(|(_, e)| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    if filename.is_empty() {
        filename = format!("msg_{msg_id}{ext}");
    }
    if ext.is_empty() && filename.contains('.') {
        ext = format!(
            ".{}",
            filename.rsplit_once('.').map(|x| x.1).unwrap_or("").to_lowercase()
        );
    }
    let mut m = Map::new();
    m.insert(
        "filename".into(),
        Value::String(sanitize_filename(Some(&filename), &format!("msg_{msg_id}"))),
    );
    m.insert("mime_type".into(), Value::String(mime_type));
    m.insert("size_bytes".into(), Value::Number(size_bytes.into()));
    m.insert("ext".into(), Value::String(ext));
    Some(m)
}

pub fn fetch_messages_sync(
    creds: &TelegramCredentials,
    chat: &str,
    search: Option<&str>,
    limit: usize,
    min_id: i32,
    max_id: i32,
    after: Option<&str>,
    before: Option<&str>,
    pdfs_only: bool,
    media_only: bool,
    extensions: &[String],
    state_file: Option<&Path>,
) -> Result<Vec<Map<String, Value>>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }
        let (peer, _title, chat_keys) = resolve_peer_ref(&client, chat).await?;
        let mut eff_min_id = min_id;
        let mut eff_after = after.map(str::to_string);
        if let Some(sf) = state_file {
            if eff_min_id <= 0 && eff_after.is_none() {
                let st = load_sync_state(sf)?;
                let (_k, entry) = resolve_chat_state_entry(&st, &chat_keys);
                eff_min_id = entry
                    .get("last_message_id")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32;
                if eff_min_id <= 0 {
                    if let Some(d) = entry.get("last_message_date").and_then(|v| v.as_str()) {
                        if !d.is_empty() {
                            eff_after = Some(d.to_string());
                        }
                    }
                }
            }
        }
        let after_dt = parse_date_bound(eff_after.as_deref(), false)?;
        let before_dt = parse_date_bound(before, true)?;
        let q = search.unwrap_or("").trim().to_string();

        let mut collected = Vec::new();
        if !q.is_empty() {
            let mut iter = client.search_messages(peer).query(&q);
            while let Some(msg) = iter
                .next()
                .await
                .map_err(|e| tg_err(format!("search_messages failed: {e}")))?
            {
                if !keep_message(
                    &msg,
                    eff_min_id,
                    max_id,
                    after_dt,
                    before_dt,
                    pdfs_only,
                    media_only,
                    extensions,
                    &mut collected,
                    limit,
                ) {
                    break;
                }
            }
        } else {
            let mut iter = client.iter_messages(peer);
            if max_id > 0 {
                iter = iter.offset_id(max_id);
            }
            if let Some(bdt) = before_dt {
                iter = iter.offset_date(bdt.timestamp() as i32);
            }
            while let Some(msg) = iter
                .next()
                .await
                .map_err(|e| tg_err(format!("iter_messages failed: {e}")))?
            {
                if !keep_message(
                    &msg,
                    eff_min_id,
                    max_id,
                    after_dt,
                    before_dt,
                    pdfs_only,
                    media_only,
                    extensions,
                    &mut collected,
                    limit,
                ) {
                    break;
                }
            }
        }
        Ok(collected)
    })
}

#[allow(clippy::too_many_arguments)]
fn keep_message(
    msg: &grammers_client::message::Message,
    min_id: i32,
    max_id: i32,
    after_dt: Option<DateTime<Utc>>,
    before_dt: Option<DateTime<Utc>>,
    pdfs_only: bool,
    media_only: bool,
    extensions: &[String],
    collected: &mut Vec<Map<String, Value>>,
    limit: usize,
) -> bool {
    let mid = msg.id();
    if min_id > 0 && mid <= min_id {
        return false;
    }
    if max_id > 0 && mid >= max_id {
        return true;
    }
    let ts_secs = msg.date().as_second();
    let msg_dt = DateTime::<Utc>::from_timestamp(ts_secs, 0).unwrap_or_else(Utc::now);
    if before_dt.is_some_and(|b| msg_dt > b) {
        return true;
    }
    if after_dt.is_some_and(|a| msg_dt < a) {
        return false;
    }
    let media = msg.media();
    let doc_info = extract_media_doc_info(mid, media.as_ref());
    if pdfs_only || !extensions.is_empty() {
        if !matches_extension_filter(doc_info.as_ref(), pdfs_only, extensions) {
            return true;
        }
    } else if media_only && doc_info.is_none() {
        return true;
    }

    let mut rec = Map::new();
    rec.insert("id".into(), Value::Number(mid.into()));
    rec.insert("date".into(), Value::String(msg_dt.to_rfc3339()));
    rec.insert(
        "sender_id".into(),
        msg.sender()
            .map(|p| Value::Number(p.id().bot_api_dialog_id().unwrap_or(0).into()))
            .unwrap_or(Value::Null),
    );
    rec.insert("text".into(), Value::String(msg.text().to_string()));
    rec.insert(
        "document".into(),
        doc_info.map(Value::Object).unwrap_or(Value::Null),
    );
    collected.push(rec);
    if limit > 0 && collected.len() >= limit {
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn download_documents_sync(
    creds: &TelegramCredentials,
    chat: &str,
    out_dir: &Path,
    search: Option<&str>,
    limit: usize,
    min_id: i32,
    max_id: i32,
    after: Option<&str>,
    before: Option<&str>,
    pdfs_only: bool,
    extensions: &[String],
    write_manifest: bool,
    dry_run: bool,
    state_file: Option<&Path>,
    retries: usize,
    stall_timeout: f64,
    file_timeout: Option<f64>,
) -> Result<Map<String, Value>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }
        let (peer, title, chat_keys) = resolve_peer_ref(&client, chat).await?;
        let mut eff_min_id = min_id;
        let mut eff_after = after.map(str::to_string);
        if let Some(sf) = state_file {
            if eff_min_id <= 0 && eff_after.is_none() {
                let st = load_sync_state(sf)?;
                let (_k, entry) = resolve_chat_state_entry(&st, &chat_keys);
                eff_min_id = entry
                    .get("last_message_id")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32;
                if eff_min_id <= 0 {
                    if let Some(d) = entry.get("last_message_date").and_then(|v| v.as_str()) {
                        if !d.is_empty() {
                            eff_after = Some(d.to_string());
                        }
                    }
                }
            }
        }
        let after_dt = parse_date_bound(eff_after.as_deref(), false)?;
        let before_dt = parse_date_bound(before, true)?;
        let q = search.unwrap_or("").trim().to_string();

        let mut msgs_to_process = Vec::new();
        if !q.is_empty() {
            let mut iter = client.search_messages(peer).query(&q);
            while let Some(msg) = iter.next().await.map_err(|e| tg_err(e.to_string()))? {
                if max_id > 0 && msg.id() >= max_id {
                    continue;
                }
                if eff_min_id > 0 && msg.id() <= eff_min_id {
                    break;
                }
                let ts_secs = msg.date().as_second();
                let msg_dt = DateTime::<Utc>::from_timestamp(ts_secs, 0).unwrap_or_else(Utc::now);
                if before_dt.is_some_and(|b| msg_dt > b) {
                    continue;
                }
                if after_dt.is_some_and(|a| msg_dt < a) {
                    break;
                }
                let doc_info = extract_media_doc_info(msg.id(), msg.media().as_ref());
                if !matches_extension_filter(doc_info.as_ref(), pdfs_only, extensions) {
                    continue;
                }
                if let Some(d) = doc_info {
                    msgs_to_process.push((msg, d));
                    if limit > 0 && msgs_to_process.len() >= limit {
                        break;
                    }
                }
            }
        } else {
            let mut iter = client.iter_messages(peer);
            if max_id > 0 {
                iter = iter.offset_id(max_id);
            }
            if let Some(bdt) = before_dt {
                iter = iter.offset_date(bdt.timestamp() as i32);
            }
            while let Some(msg) = iter.next().await.map_err(|e| tg_err(e.to_string()))? {
                if eff_min_id > 0 && msg.id() <= eff_min_id {
                    break;
                }
                let ts_secs = msg.date().as_second();
                let msg_dt = DateTime::<Utc>::from_timestamp(ts_secs, 0).unwrap_or_else(Utc::now);
                if before_dt.is_some_and(|b| msg_dt > b) {
                    continue;
                }
                if after_dt.is_some_and(|a| msg_dt < a) {
                    break;
                }
                let doc_info = extract_media_doc_info(msg.id(), msg.media().as_ref());
                if !matches_extension_filter(doc_info.as_ref(), pdfs_only, extensions) {
                    continue;
                }
                if let Some(d) = doc_info {
                    msgs_to_process.push((msg, d));
                    if limit > 0 && msgs_to_process.len() >= limit {
                        break;
                    }
                }
            }
        }

        let dest_dir = PathBuf::from(expand_tilde(&out_dir.to_string_lossy()));
        if !dry_run {
            std::fs::create_dir_all(&dest_dir)?;
        }

        let mut downloaded = 0usize;
        let mut skipped = 0usize;
        let mut records = Vec::new();
        let max_attempts = retries.max(1);

        for (msg, doc_info) in msgs_to_process {
            let mid = msg.id() as i64;
            let filename = doc_info["filename"].as_str().unwrap_or("file.bin");
            let expected_size = doc_info["size_bytes"].as_u64().unwrap_or(0);
            let (target_path, already_exists) =
                plan_download_path(&dest_dir, filename, mid, expected_size);
            let ts_secs = msg.date().as_second();
            let msg_dt = DateTime::<Utc>::from_timestamp(ts_secs, 0).unwrap_or_else(Utc::now);

            let mut rec = Map::new();
            rec.insert("id".into(), Value::Number(mid.into()));
            rec.insert("date".into(), Value::String(msg_dt.to_rfc3339()));
            rec.insert("text".into(), Value::String(msg.text().to_string()));
            rec.insert("document".into(), Value::Object(doc_info.clone()));
            rec.insert(
                "local_path".into(),
                Value::String(target_path.to_string_lossy().into_owned()),
            );

            if already_exists {
                rec.insert("status".into(), Value::String("skipped_existing".into()));
                skipped += 1;
                records.push(rec);
                continue;
            }
            if dry_run {
                rec.insert("status".into(), Value::String("would_download".into()));
                records.push(rec);
                continue;
            }

            let part_path = target_path.with_file_name(format!(
                "{}.part",
                target_path.file_name().and_then(|s| s.to_str()).unwrap_or("dl")
            ));
            let mut saved = false;
            let mut last_error: Option<String> = None;
            if let Some(media) = msg.media() {
                for attempt in 1..=max_attempts {
                    if part_path.exists() {
                        let _ = std::fs::remove_file(&part_path);
                    }
                    match download_media_with_watchdog(
                        &client,
                        &media,
                        &part_path,
                        stall_timeout,
                        file_timeout,
                    )
                    .await
                    {
                        Ok(()) => {
                            saved = true;
                            break;
                        }
                        Err(e) => {
                            last_error = Some(e.to_string());
                            if attempt < max_attempts {
                                tokio::time::sleep(Duration::from_secs((5 * attempt) as u64)).await;
                            }
                        }
                    }
                }
            }
            if saved && part_path.exists() {
                std::fs::rename(&part_path, &target_path)?;
                rec.insert("status".into(), Value::String("downloaded".into()));
                downloaded += 1;
            } else {
                if part_path.exists() {
                    let _ = std::fs::remove_file(&part_path);
                }
                rec.insert("status".into(), Value::String("empty_or_failed".into()));
                if let Some(err) = last_error {
                    rec.insert("error".into(), Value::String(err));
                }
            }
            records.push(rec);
        }

        let mut manifest_path = Value::Null;
        if write_manifest && !dry_run {
            let mpath = dest_dir.join("manifest.json");
            let text = serde_json::to_string_pretty(
                &Value::Array(records.iter().cloned().map(Value::Object).collect()),
            )
            .map_err(|e| tg_err(e.to_string()))?
                + "\n";
            std::fs::write(&mpath, text)?;
            manifest_path = Value::String(mpath.to_string_lossy().into_owned());
        }

        let mut sync_state = Value::Null;
        if let Some(sf) = state_file {
            if !dry_run && !records.is_empty() {
                let entry = update_sync_state_from_records(sf, &chat_keys, &records, &title)?;
                sync_state = Value::Object(entry);
            }
        }

        let mut out = Map::new();
        out.insert("chat".into(), Value::String(chat.to_string()));
        out.insert(
            "out_dir".into(),
            Value::String(dest_dir.to_string_lossy().into_owned()),
        );
        out.insert("matched".into(), Value::Number(records.len().into()));
        out.insert("downloaded".into(), Value::Number(downloaded.into()));
        out.insert("skipped".into(), Value::Number(skipped.into()));
        out.insert("manifest_path".into(), manifest_path);
        out.insert("sync_state".into(), sync_state);
        out.insert(
            "items".into(),
            Value::Array(records.into_iter().map(Value::Object).collect()),
        );
        Ok(out)
    })
}

async fn download_media_with_watchdog(
    client: &Client,
    media: &Media,
    part_path: &Path,
    stall_timeout: f64,
    file_timeout: Option<f64>,
) -> Result<()> {
    let mut download = client.iter_download(media);
    let mut file = tokio::fs::File::create(part_path).await?;
    let deadline = file_timeout.map(|ft| tokio::time::Instant::now() + Duration::from_secs_f64(ft));
    let mut written: u64 = 0;

    loop {
        if let Some(dl) = deadline {
            if tokio::time::Instant::now() > dl {
                return Err(tg_err(format!(
                    "exceeded total timeout ({:.1} MiB done)",
                    written as f64 / (1024.0 * 1024.0)
                )));
            }
        }
        let chunk_res = tokio::time::timeout(
            Duration::from_secs_f64(stall_timeout.max(0.05)),
            download.next(),
        )
        .await
        .map_err(|_| {
            tg_err(format!(
                "no progress for {stall_timeout:.0}s (stuck at {:.1} MiB)",
                written as f64 / (1024.0 * 1024.0)
            ))
        })?;

        match chunk_res {
            Ok(Some(chunk)) => {
                written += chunk.len() as u64;
                file.write_all(&chunk).await?;
            }
            Ok(None) => break,
            Err(e) => return Err(tg_err(format!("Telegram download chunk error: {e}"))),
        }
    }
    file.flush().await?;
    Ok(())
}

pub fn send_message_sync(
    creds: &TelegramCredentials,
    chat: &str,
    text: &str,
    reply_to: Option<i32>,
) -> Result<Map<String, Value>> {
    let rt = runtime()?;
    rt.block_on(async {
        let (client, _) = connect_client(creds).await?;
        if !client
            .is_authorized()
            .await
            .map_err(|e| tg_err(e.to_string()))?
        {
            return Err(tg_err(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first.",
            ));
        }
        let (peer, _title, _keys) = resolve_peer_ref(&client, chat).await?;
        let mut msg = InputMessage::new().text(text);
        if let Some(rid) = reply_to {
            msg = msg.reply_to(Some(rid));
        }
        let sent = client
            .send_message(peer, msg)
            .await
            .map_err(|e| tg_err(format!("send_message failed: {e}")))?;
        let mut out = Map::new();
        out.insert("id".into(), Value::Number(sent.id().into()));
        out.insert("chat".into(), Value::String(chat.to_string()));
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_and_plan_download() {
        assert_eq!(sanitize_filename(Some("ग्रन्थमाला/Rig:1.pdf"), "msg_1"), "Rig_1.pdf");
        let tmp = std::env::temp_dir().join("tg_plan_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("a.pdf"), b"12345").unwrap();
        let (p1, skip1) = plan_download_path(&tmp, "a.pdf", 10, 5);
        assert!(skip1);
        assert_eq!(p1, tmp.join("a.pdf"));
        let (p2, skip2) = plan_download_path(&tmp, "a.pdf", 99, 999);
        assert!(!skip2);
        assert_eq!(p2.file_name().unwrap().to_str().unwrap(), "a__99.pdf");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
