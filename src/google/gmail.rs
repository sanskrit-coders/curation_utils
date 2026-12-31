//! Gmail API v1 helper backed by `google-gmail1`, `yup-oauth2`, and `pulldown-cmark`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE as B64_URL};
use base64::Engine;
use google_gmail1::api::{
    BatchModifyMessagesRequest, Message, MessagePart, ModifyMessageRequest, Scope,
};
use google_gmail1::Gmail;
use pulldown_cmark::{Event, Options, Parser};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::file_helper::FileHelperError;
use crate::google::api_helper::{build_authenticator, build_https_connector, HttpsClientConnector};

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const DEFAULT_GOOGLE_KEY: &str =
    "~/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/ocr_app_oauth.json";
pub const DEFAULT_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://www.googleapis.com/auth/gmail.send",
    "https://www.googleapis.com/auth/gmail.modify",
];
pub const METADATA_HEADERS: &[&str] = &[
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "References",
    "List-Id",
];
pub const DEFAULT_GMAIL_FONT_SIZE: &str = "large";

const KNOWN_HARNESS_NAMES: &[&str] = &[
    "antigravity",
    "agy",
    "opencode",
    "copilot",
    "github copilot",
    "kilo",
    "kilo code",
    "muse",
    "muse code",
    "vibe",
    "mistral vibe",
    "junie",
    "intellij air",
    "air",
    "claude code",
    "codex",
    "codex cli",
    "gemini cli",
];

fn gmail_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}/{rest}");
        }
    }
    path.to_string()
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

pub fn default_google_key() -> String {
    let env_val = std::env::var("GMAIL_OAUTH_CLIENT").unwrap_or_default();
    let trimmed = env_val.trim();
    if !trimmed.is_empty() {
        expand_tilde(trimmed)
    } else {
        expand_tilde(DEFAULT_GOOGLE_KEY)
    }
}

pub fn default_token_file(google_key: Option<&str>) -> String {
    let env_val = std::env::var("GMAIL_TOKEN_PATH").unwrap_or_default();
    let trimmed = env_val.trim();
    if !trimmed.is_empty() {
        return expand_tilde(trimmed);
    }
    let key_path = google_key
        .map(expand_tilde)
        .unwrap_or_else(default_google_key);
    let abs = std::fs::canonicalize(&key_path).unwrap_or_else(|_| {
        let p = PathBuf::from(&key_path);
        if p.is_absolute() {
            p
        } else {
            std::env::current_dir().unwrap_or_default().join(p)
        }
    });
    abs.parent()
        .unwrap_or_else(|| Path::new("."))
        .join("gmail_tokens.json")
        .to_string_lossy()
        .into_owned()
}

pub fn extract_header(headers: &[(String, String)], name: &str) -> String {
    for (k, v) in headers {
        if k.eq_ignore_ascii_case(name) {
            return v.trim().to_string();
        }
    }
    String::new()
}

pub fn normalize_reply_subject(subject: &str) -> String {
    let cleaned = subject.trim();
    if cleaned.is_empty() {
        return "Re:".to_string();
    }
    if cleaned.len() >= 3 && cleaned[..3].eq_ignore_ascii_case("re:") {
        cleaned.to_string()
    } else {
        format!("Re: {cleaned}")
    }
}

pub fn merge_references(existing_references: &str, parent_message_id: &str) -> String {
    let mut tokens: Vec<String> = existing_references
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let parent = parent_message_id.trim();
    if !parent.is_empty() && !tokens.iter().any(|t| t == parent) {
        tokens.push(parent.to_string());
    }
    tokens.join(" ")
}

pub fn format_agent_attribution(llm_name: &str, prompt: &str) -> Result<String> {
    let clean_llm = llm_name.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean_prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean_llm.is_empty() || clean_prompt.is_empty() {
        return Err(gmail_err(
            "Both llm_name and prompt are required for agent email attribution.",
        ));
    }
    let lowered = clean_llm.to_lowercase();
    if KNOWN_HARNESS_NAMES.contains(&lowered.as_str()) {
        return Err(gmail_err(format!(
            "{clean_llm:?} is a harness/client name, not an underlying LLM model name (use e.g. 'Gemini 4 Hydrogen', 'Claude Opus 4.6', 'GPT-5.4')."
        )));
    }
    Ok(format!(
        "Sent by {clean_llm} on behest of vishvAsa's prompt - {{{clean_prompt}}}"
    ))
}

pub fn prepend_agent_attribution(body: &str, llm_name: &str, prompt: &str) -> Result<String> {
    let header = format_agent_attribution(llm_name, prompt)?;
    let clean_llm = llm_name.split_whitespace().collect::<Vec<_>>().join(" ");
    let stripped = body.trim_start_matches('\n');
    let prefix = format!("Sent by {clean_llm} on behest of vishvAsa's prompt - ");
    if stripped.starts_with(&prefix) {
        return Ok(body.to_string());
    }
    if stripped.is_empty() {
        Ok(format!("{header}\n"))
    } else {
        Ok(format!("{header}\n\n{stripped}"))
    }
}

pub fn prepend_review_header(
    body: &str,
    confidence: &str,
    open_question: &str,
    bold: bool,
) -> String {
    let mut parts = Vec::new();
    let clean_conf = confidence.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean_q = open_question.split_whitespace().collect::<Vec<_>>().join(" ");
    if !clean_conf.is_empty() {
        parts.push(if bold {
            format!("**Confidence:** {clean_conf}")
        } else {
            format!("Confidence: {clean_conf}")
        });
    }
    if !clean_q.is_empty() {
        parts.push(if bold {
            format!("**Open question:** {clean_q}")
        } else {
            format!("Open question: {clean_q}")
        });
    }
    if parts.is_empty() {
        return body.to_string();
    }
    let line = parts.join(" | ");
    let plain_line = line.replace("**", "");
    let stripped = body.trim_start_matches('\n');
    if stripped.starts_with(&line) || stripped.starts_with(&plain_line) {
        return body.to_string();
    }
    if stripped.is_empty() {
        format!("{line}\n")
    } else {
        format!("{line}\n\n{stripped}")
    }
}

pub fn apply_gmail_inline_styles(html_fragment: &str, font_size: &str) -> String {
    let fs = if font_size.trim().is_empty() {
        DEFAULT_GMAIL_FONT_SIZE
    } else {
        font_size.trim()
    };

    // Inline <code> (not immediately preceded by <pre>)
    let mut styled = String::with_capacity(html_fragment.len() + 256);
    let mut rest = html_fragment;
    while let Some(idx) = rest.find("<code") {
        let (before, after) = rest.split_at(idx);
        styled.push_str(before);
        let preceded_by_pre = before.ends_with("<pre>");
        let next_ch = after.as_bytes().get(5).copied();
        let is_tag_boundary = matches!(next_ch, Some(b'>' | b' ' | b'\t' | b'\n'));
        let has_style = after
            .find('>')
            .map(|end| after[..end].contains("style="))
            .unwrap_or(false);
        if !preceded_by_pre && is_tag_boundary && !has_style {
            styled.push_str("<code style=\"font-family: inherit; background: #f3f4f6; padding: 1px 4px; border-radius: 3px;\"");
            rest = &after[5..];
        } else {
            styled.push_str("<code");
            rest = &after[5..];
        }
    }
    styled.push_str(rest);

    let tag_styles: &[(&str, String)] = &[
        ("p", format!("margin: 0 0 0.75em 0; font-size: {fs};")),
        ("ul", format!("margin: 0 0 0.75em 0; padding-left: 1.5em; font-size: {fs};")),
        ("ol", format!("margin: 0 0 0.75em 0; padding-left: 1.5em; font-size: {fs};")),
        ("li", format!("margin: 0.25em 0; font-size: {fs};")),
        (
            "blockquote",
            format!("margin: 0.5em 0 0.75em 0.5em; padding: 0.25em 0 0.25em 0.8em; border-left: 3px solid #cbd5e1; color: #334155; font-size: {fs};"),
        ),
        ("h1", "margin: 0.8em 0 0.4em 0; font-size: x-large; font-weight: bold;".to_string()),
        ("h2", "margin: 0.8em 0 0.4em 0; font-size: x-large; font-weight: bold;".to_string()),
        ("h3", format!("margin: 0.7em 0 0.35em 0; font-size: {fs}; font-weight: bold;")),
        ("table", format!("border-collapse: collapse; margin: 0.5em 0 0.75em 0; font-size: {fs};")),
        ("th", format!("border: 1px solid #cbd5e1; padding: 4px 8px; text-align: left; font-size: {fs};")),
        ("td", format!("border: 1px solid #cbd5e1; padding: 4px 8px; font-size: {fs};")),
        (
            "pre",
            "background: #f3f4f6; padding: 8px 12px; border-radius: 4px; overflow-x: auto; font-size: medium;".to_string(),
        ),
    ];

    for (tag, style) in tag_styles {
        let open_pat = format!("<{tag}");
        let mut out = String::with_capacity(styled.len() + 64);
        let mut cur = styled.as_str();
        while let Some(idx) = cur.find(&open_pat) {
            let (before, after) = cur.split_at(idx);
            out.push_str(before);
            let next_ch = after.as_bytes().get(open_pat.len()).copied();
            let is_boundary = matches!(next_ch, Some(b'>' | b' ' | b'\t' | b'\n'));
            let has_style = after
                .find('>')
                .map(|end| after[..end].contains("style="))
                .unwrap_or(false);
            if is_boundary && !has_style {
                out.push_str(&format!("<{tag} style=\"{style}\""));
                cur = &after[open_pat.len()..];
            } else {
                out.push_str(&open_pat);
                cur = &after[open_pat.len()..];
            }
        }
        out.push_str(cur);
        styled = out;
    }

    styled
}

pub fn markdown_to_gmail_html(md_text: &str, font_size: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);

    let parser = Parser::new_ext(md_text, opts).map(|event| match event {
        Event::SoftBreak => Event::HardBreak,
        Event::Html(h) | Event::InlineHtml(h) => Event::Text(h),
        other => other,
    });

    let mut fragment = String::new();
    pulldown_cmark::html::push_html(&mut fragment, parser);
    let styled = apply_gmail_inline_styles(&fragment, font_size);
    let fs = if font_size.trim().is_empty() {
        DEFAULT_GMAIL_FONT_SIZE
    } else {
        font_size.trim()
    };
    format!(
        "<div dir=\"auto\" style=\"font-family: sans-serif; font-size: {fs}; line-height: 1.5; color: #222222;\">\n{styled}\n</div>"
    )
}

pub fn is_rate_limit_error(err: &str) -> bool {
    let lower = err.to_lowercase();
    err.contains("rateLimitExceeded")
        || err.contains("userRateLimitExceeded")
        || err.contains("HttpError 429")
        || err.contains(" 429 ")
        || (err.contains("HttpError 403") && lower.contains("quota"))
        || (err.contains("403") && lower.contains("quota"))
}

pub fn extract_group_addresses(
    messages: &[BTreeMap<String, String>],
    domain: &str,
    exclude_substrings: &[String],
) -> Vec<String> {
    let pat = format!(r"[\w.+-]+@{}", regex::escape(domain));
    let re = Regex::new(&pat).unwrap();
    let excludes: Vec<String> = exclude_substrings
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for msg in messages {
        let blob = format!(
            "{} {}",
            msg.get("to").map(String::as_str).unwrap_or(""),
            msg.get("cc").map(String::as_str).unwrap_or("")
        );
        for m in re.find_iter(&blob) {
            let addr = m.as_str();
            let low = addr.to_lowercase();
            if excludes.iter().any(|ex| low.contains(ex)) {
                continue;
            }
            if seen.insert(low) {
                found.push(addr.to_string());
            }
        }
    }
    found
}

pub fn pick_reply_parent(
    messages: &[BTreeMap<String, String>],
    preferred_recipient: Option<&str>,
) -> Result<(BTreeMap<String, String>, bool)> {
    if messages.is_empty() {
        return Err(gmail_err("Cannot pick reply parent from an empty message list."));
    }
    if let Some(pref) = preferred_recipient {
        let needle = pref.to_lowercase();
        let mut last_match = None;
        for (idx, msg) in messages.iter().enumerate() {
            let has_mid = msg
                .get("message_id")
                .is_some_and(|s| !s.is_empty());
            if has_mid {
                let blob = format!(
                    "{} {} {}",
                    msg.get("to").map(String::as_str).unwrap_or(""),
                    msg.get("cc").map(String::as_str).unwrap_or(""),
                    msg.get("list_id").map(String::as_str).unwrap_or("")
                )
                .to_lowercase();
                if blob.contains(&needle) {
                    last_match = Some((idx, msg));
                }
            }
        }
        if let Some((idx, msg)) = last_match {
            return Ok((msg.clone(), idx < messages.len() - 1));
        }
    }
    for (idx, msg) in messages.iter().enumerate().rev() {
        if msg.get("message_id").is_some_and(|s| !s.is_empty()) {
            return Ok((msg.clone(), idx < messages.len() - 1));
        }
    }
    Ok((messages.last().unwrap().clone(), false))
}

fn encode_rfc2047_if_needed(value: &str) -> String {
    if value.is_ascii() {
        value.to_string()
    } else {
        format!("=?utf-8?b?{}?=", B64_STD.encode(value.as_bytes()))
    }
}

pub fn build_rfc2822_raw(
    to: &str,
    subject: &str,
    body: &str,
    cc: Option<&str>,
    bcc: Option<&str>,
    in_reply_to: Option<&str>,
    references: Option<&str>,
    html_body: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("To: {}", encode_rfc2047_if_needed(to.trim())));
    if let Some(c) = cc {
        if !c.trim().is_empty() {
            lines.push(format!("Cc: {}", encode_rfc2047_if_needed(c.trim())));
        }
    }
    if let Some(b) = bcc {
        if !b.trim().is_empty() {
            lines.push(format!("Bcc: {}", encode_rfc2047_if_needed(b.trim())));
        }
    }
    lines.push(format!("Subject: {}", encode_rfc2047_if_needed(subject.trim())));
    if let Some(irt) = in_reply_to {
        if !irt.trim().is_empty() {
            lines.push(format!("In-Reply-To: {}", irt.trim()));
        }
    }
    if let Some(refs) = references {
        if !refs.trim().is_empty() {
            lines.push(format!("References: {}", refs.trim()));
        }
    }
    lines.push("MIME-Version: 1.0".to_string());

    if let Some(html) = html_body {
        let boundary = format!("===curation_utils_alt_{}===", rand::random::<u64>());
        lines.push(format!(
            "Content-Type: multipart/alternative; boundary=\"{boundary}\""
        ));
        lines.push(String::new());
        lines.push(format!("--{boundary}"));
        lines.push("Content-Type: text/plain; charset=\"utf-8\"".to_string());
        lines.push("Content-Transfer-Encoding: base64".to_string());
        lines.push(String::new());
        lines.push(B64_STD.encode(body.as_bytes()));
        lines.push(format!("--{boundary}"));
        lines.push("Content-Type: text/html; charset=\"utf-8\"".to_string());
        lines.push("Content-Transfer-Encoding: base64".to_string());
        lines.push(String::new());
        lines.push(B64_STD.encode(html.as_bytes()));
        lines.push(format!("--{boundary}--"));
    } else {
        lines.push("Content-Type: text/plain; charset=\"utf-8\"".to_string());
        lines.push("Content-Transfer-Encoding: base64".to_string());
        lines.push(String::new());
        lines.push(B64_STD.encode(body.as_bytes()));
    }

    let raw_bytes = lines.join("\r\n");
    B64_URL.encode(raw_bytes.as_bytes())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuiltPayload {
    pub to: String,
    pub cc: Option<String>,
    pub bcc: Option<String>,
    pub subject: String,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub raw: String,
    pub thread_id: Option<String>,
}

pub fn build_message_payload(
    to: &str,
    subject: Option<&str>,
    body: &str,
    cc: Option<&str>,
    bcc: Option<&str>,
    reply_to: Option<&BTreeMap<String, String>>,
    html_body: Option<&str>,
    markdown_html: bool,
    font_size: &str,
) -> Result<BuiltPayload> {
    let mut resolved_subject = subject.unwrap_or("").trim().to_string();
    if resolved_subject.is_empty() {
        if let Some(rt) = reply_to {
            resolved_subject =
                normalize_reply_subject(rt.get("subject").map(String::as_str).unwrap_or(""));
        }
    }
    if resolved_subject.is_empty() {
        return Err(gmail_err(
            "A non-empty email subject (or reply_to message) is required.",
        ));
    }

    let mut in_reply_to = None;
    let mut references = None;
    let mut thread_id = None;
    if let Some(rt) = reply_to {
        if let Some(pid) = rt.get("message_id").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            in_reply_to = Some(pid.to_string());
            let merged = merge_references(
                rt.get("references").map(String::as_str).unwrap_or(""),
                pid,
            );
            if !merged.is_empty() {
                references = Some(merged);
            }
        }
        if let Some(tid) = rt.get("threadId").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            thread_id = Some(tid.to_string());
        }
    }

    let computed_html = if html_body.is_none() && markdown_html {
        Some(markdown_to_gmail_html(body, font_size))
    } else {
        html_body.map(str::to_string)
    };

    let raw = build_rfc2822_raw(
        to,
        &resolved_subject,
        body,
        cc,
        bcc,
        in_reply_to.as_deref(),
        references.as_deref(),
        computed_html.as_deref(),
    );

    Ok(BuiltPayload {
        to: to.trim().to_string(),
        cc: cc.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        bcc: bcc.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        subject: resolved_subject,
        in_reply_to,
        references,
        raw,
        thread_id,
    })
}

pub fn resolve_manifest_recipients(
    draft: &Map<String, Value>,
    recipient_mode: &str,
    self_email: Option<&str>,
    excluded_groups: &[String],
) -> Result<(Vec<String>, Option<Vec<String>>)> {
    let excludes: Vec<String> = excluded_groups
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    if recipient_mode == "self-only" {
        let em = self_email.filter(|s| !s.is_empty()).ok_or_else(|| {
            gmail_err("self_email is required when recipient_mode='self-only'.")
        })?;
        return Ok((vec![em.to_string()], None));
    }

    let to_list: Vec<String> = match draft.get("to") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.is_empty())
            .collect(),
        _ => {
            return Err(gmail_err(format!(
                "Draft {:?} is missing a valid 'to' field.",
                draft.get("id")
            )))
        }
    };

    let filtered_to: Vec<String> = to_list
        .into_iter()
        .filter(|a| {
            let low = a.to_lowercase();
            !excludes.iter().any(|ex| low.contains(ex))
        })
        .collect();
    if filtered_to.is_empty() {
        return Err(gmail_err(format!(
            "Draft {:?} has no remaining 'to' recipients after exclusions.",
            draft.get("id")
        )));
    }

    match recipient_mode {
        "list-only" => Ok((filtered_to, None)),
        "preserve-groups" => {
            let others: Vec<String> = draft
                .get("other_groups")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .filter(|g| !g.is_empty())
                        .filter(|g| {
                            let low = g.to_lowercase();
                            !excludes.iter().any(|ex| low.contains(ex))
                        })
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            Ok((
                filtered_to,
                if others.is_empty() { None } else { Some(others) },
            ))
        }
        other => Err(gmail_err(format!("Unknown recipient_mode: {other:?}"))),
    }
}

pub struct GmailClient {
    hub: Gmail<HttpsClientConnector>,
    auth: yup_oauth2::authenticator::Authenticator<HttpsClientConnector>,
    rt: tokio::runtime::Runtime,
}

impl GmailClient {
    pub fn connect(
        google_key: Option<&str>,
        token_file: Option<&str>,
        scopes: Option<&[String]>,
        interactive: bool,
    ) -> Result<Self> {
        let rt = runtime()?;
        let key_path = PathBuf::from(
            google_key
                .map(expand_tilde)
                .unwrap_or_else(default_google_key),
        );
        let tok_path = PathBuf::from(
            token_file
                .map(expand_tilde)
                .unwrap_or_else(|| default_token_file(Some(&key_path.to_string_lossy()))),
        );
        let scope_refs: Vec<&str> = match scopes {
            Some(s) => s.iter().map(String::as_str).collect(),
            None => DEFAULT_SCOPES.to_vec(),
        };
        let connector = build_https_connector()?;
        let client = google_gmail1::hyper_util::client::legacy::Client::builder(
            google_gmail1::hyper_util::rt::TokioExecutor::new(),
        )
        .build(connector);
        let auth = rt.block_on(build_authenticator(
            None,
            Some(&tok_path),
            Some(&key_path),
            &scope_refs,
            interactive,
        ))?;
        let hub = Gmail::new(client, auth.clone());
        Ok(Self { hub, auth, rt })
    }

    pub fn ensure_scopes(&self, scopes: &[&str]) -> Result<()> {
        let req_scopes: Vec<&str> = if scopes.is_empty() {
            DEFAULT_SCOPES.to_vec()
        } else {
            scopes.to_vec()
        };
        self.rt
            .block_on(self.auth.token(&req_scopes))
            .map_err(|e| gmail_err(format!("Gmail OAuth token acquisition failed: {e}")))?;
        Ok(())
    }

    pub fn get_profile(&self, user_id: &str) -> Result<Value> {
        let (_, profile) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .get_profile(user_id)
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Readonly)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail get_profile failed: {e}")))?;
        serde_json::to_value(profile).map_err(|e| gmail_err(e.to_string()))
    }

    pub fn list_messages(
        &self,
        query: &str,
        max_results: u32,
        user_id: &str,
    ) -> Result<Vec<BTreeMap<String, String>>> {
        let (_, resp) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .messages_list(user_id)
                    .q(query)
                    .max_results(max_results)
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Readonly)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail messages.list failed: {e}")))?;
        let mut results = Vec::new();
        for item in resp.messages.unwrap_or_default() {
            let Some(id) = item.id else { continue };
            let mut call = self
                .hub
                .users()
                .messages_get(user_id, &id)
                .format("metadata")
                .clear_scopes()
                .add_scope(google_gmail1::api::Scope::Readonly);
            for h in METADATA_HEADERS {
                call = call.add_metadata_headers(h);
            }
            let (_, detail) = self
                .rt
                .block_on(call.doit())
                .map_err(|e| gmail_err(format!("Gmail messages.get failed: {e}")))?;
            results.push(summarize_api_message(&detail));
        }
        Ok(results)
    }

    pub fn list_threads(
        &self,
        query: &str,
        max_results: Option<usize>,
        user_id: &str,
    ) -> Result<Vec<BTreeMap<String, String>>> {
        let mut threads = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let page_size = match max_results {
                Some(max) => {
                    let rem = max.saturating_sub(threads.len());
                    if rem == 0 {
                        break;
                    }
                    rem.min(500) as u32
                }
                None => 500,
            };
            let mut call = self
                .hub
                .users()
                .threads_list(user_id)
                .q(query)
                .max_results(page_size)
                .clear_scopes()
                .add_scope(google_gmail1::api::Scope::Readonly);
            if let Some(pt) = page_token.as_deref() {
                call = call.page_token(pt);
            }
            let (_, resp) = self
                .rt
                .block_on(call.doit())
                .map_err(|e| gmail_err(format!("Gmail threads.list failed: {e}")))?;
            for item in resp.threads.unwrap_or_default() {
                let mut m = BTreeMap::new();
                m.insert("id".into(), item.id.unwrap_or_default());
                m.insert("snippet".into(), item.snippet.unwrap_or_default());
                m.insert(
                    "historyId".into(),
                    item.history_id.map(|h| h.to_string()).unwrap_or_default(),
                );
                threads.push(m);
                if max_results.is_some_and(|max| threads.len() >= max) {
                    return Ok(threads);
                }
            }
            page_token = resp.next_page_token;
            if page_token.is_none() {
                break;
            }
        }
        Ok(threads)
    }

    pub fn get_thread_messages(
        &self,
        thread_id: &str,
        user_id: &str,
    ) -> Result<Vec<BTreeMap<String, String>>> {
        let mut call = self
            .hub
            .users()
            .threads_get(user_id, thread_id)
            .format("metadata")
            .clear_scopes()
            .add_scope(google_gmail1::api::Scope::Readonly);
        for h in METADATA_HEADERS {
            call = call.add_metadata_headers(h);
        }
        let (_, detail) = self
            .rt
            .block_on(call.doit())
            .map_err(|e| gmail_err(format!("Gmail threads.get failed: {e}")))?;
        Ok(detail
            .messages
            .unwrap_or_default()
            .iter()
            .map(summarize_api_message)
            .collect())
    }

    /// Like `get_thread_messages`, but fetches `format="full"` and decodes the
    /// best body part per message. Extra keys vs the metadata summarizer:
    /// `body` (decoded text; plain preferred over html) and `body_format`
    /// (`"plain"` / `"html"` / `""` when no text part exists).
    pub fn get_thread_messages_full(
        &self,
        thread_id: &str,
        user_id: &str,
    ) -> Result<Vec<BTreeMap<String, String>>> {
        let (_, detail) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .threads_get(user_id, thread_id)
                    .format("full")
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Readonly)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail threads.get (full) failed: {e}")))?;
        Ok(detail
            .messages
            .unwrap_or_default()
            .iter()
            .map(summarize_full_api_message)
            .collect())
    }

    pub fn get_message(
        &self,
        msg_id: &str,
        format: &str,
        user_id: &str,
    ) -> Result<Value> {
        let (_, detail) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .messages_get(user_id, msg_id)
                    .format(format)
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Readonly)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail messages.get failed: {e}")))?;
        serde_json::to_value(detail).map_err(|e| gmail_err(e.to_string()))
    }

    pub fn get_attachment(
        &self,
        msg_id: &str,
        attachment_id: &str,
        user_id: &str,
    ) -> Result<Vec<u8>> {
        let (_, body) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .messages_attachments_get(user_id, msg_id, attachment_id)
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Readonly)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail messages.attachments.get failed: {e}")))?;
        Ok(body.data.unwrap_or_default())
    }

    pub fn send_raw(
        &self,
        raw_b64url: &str,
        thread_id: Option<&str>,
        user_id: &str,
        label_ids: Option<&[String]>,
    ) -> Result<Value> {
        let msg = Message {
            raw: Some(B64_URL.decode(raw_b64url).unwrap_or_else(|_| raw_b64url.as_bytes().to_vec())),
            thread_id: thread_id.filter(|s| !s.is_empty()).map(str::to_string),
            label_ids: label_ids.filter(|l| !l.is_empty()).map(|l| l.to_vec()),
            ..Default::default()
        };
        let empty = std::io::Cursor::new(Vec::<u8>::new());
        let mime_type: mime::Mime = "message/rfc822".parse().unwrap();
        let (_, sent) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .messages_send(msg, user_id)
                    .clear_scopes()
                    .add_scope(google_gmail1::api::Scope::Send)
                    .upload(empty, mime_type),
            )
            .map_err(|e| gmail_err(format!("Gmail messages.send failed: {e}")))?;
        serde_json::to_value(sent).map_err(|e| gmail_err(e.to_string()))
    }

    pub fn send_raw_with_retry(
        &self,
        raw_b64url: &str,
        thread_id: Option<&str>,
        user_id: &str,
        label_ids: Option<&[String]>,
        max_retries: usize,
        base_backoff_secs: f64,
    ) -> Result<Value> {
        let attempts = max_retries.max(1);
        for attempt in 1..=attempts {
            match self.send_raw(raw_b64url, thread_id, user_id, label_ids) {
                Ok(v) => return Ok(v),
                Err(e) if attempt < attempts && is_rate_limit_error(&e.to_string()) => {
                    std::thread::sleep(Duration::from_secs_f64(base_backoff_secs * attempt as f64));
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }

    pub fn modify_message(
        &self,
        msg_id: &str,
        add_label_ids: &[String],
        remove_label_ids: &[String],
        user_id: &str,
    ) -> Result<Value> {
        let req = ModifyMessageRequest {
            add_label_ids: (!add_label_ids.is_empty()).then(|| add_label_ids.to_vec()),
            remove_label_ids: (!remove_label_ids.is_empty()).then(|| remove_label_ids.to_vec()),
        };
        let (_, msg) = self
            .rt
            .block_on(
                self.hub
                    .users()
                    .messages_modify(req, user_id, msg_id)
                    .clear_scopes()
                    .add_scope(Scope::Modify)
                    .doit(),
            )
            .map_err(|e| gmail_err(format!("Gmail messages.modify failed: {e}")))?;
        serde_json::to_value(msg).map_err(|e| gmail_err(e.to_string()))
    }

    pub fn batch_modify_messages(
        &self,
        msg_ids: &[String],
        add_label_ids: &[String],
        remove_label_ids: &[String],
        user_id: &str,
    ) -> Result<usize> {
        let clean_ids: Vec<String> = msg_ids
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if clean_ids.is_empty() {
            return Ok(0);
        }
        let mut modified = 0usize;
        for chunk in clean_ids.chunks(1000) {
            let req = BatchModifyMessagesRequest {
                ids: Some(chunk.to_vec()),
                add_label_ids: (!add_label_ids.is_empty()).then(|| add_label_ids.to_vec()),
                remove_label_ids: (!remove_label_ids.is_empty())
                    .then(|| remove_label_ids.to_vec()),
            };
            self.rt
                .block_on(
                    self.hub
                        .users()
                        .messages_batch_modify(req, user_id)
                        .clear_scopes()
                        .add_scope(Scope::Modify)
                        .doit(),
                )
                .map_err(|e| gmail_err(format!("Gmail messages.batchModify failed: {e}")))?;
            modified += chunk.len();
        }
        Ok(modified)
    }

    pub fn mark_messages_read(&self, msg_ids: &[String], user_id: &str) -> Result<usize> {
        self.batch_modify_messages(msg_ids, &[], &["UNREAD".to_string()], user_id)
    }
}

pub fn parse_ci_failure_subject(subject: &str) -> Option<(String, String, String)> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"^\[([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)\]\s+Run failed:\s+(.+?)\s+-\s+([^\s(]+)\s+\([0-9a-fA-F]+\)\s*$",
        )
        .unwrap()
    });
    let caps = re.captures(subject.trim())?;
    Some((
        caps[1].to_string(),
        caps[2].trim().to_string(),
        caps[3].trim().to_string(),
    ))
}

pub fn is_github_workflow_fixed(repo: &str, workflow: &str, branch: &str) -> (bool, String) {
    let out = std::process::Command::new("gh")
        .args([
            "run",
            "list",
            "-R",
            repo,
            "--branch",
            branch,
            "--limit",
            "20",
            "--json",
            "workflowName,status,conclusion,databaseId,url",
        ])
        .output();
    let output = match out {
        Ok(o) => o,
        Err(e) => return (false, format!("gh_spawn_error:{e}")),
    };
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return (
            false,
            format!(
                "gh_error:{}",
                if err.is_empty() {
                    output.status.code().unwrap_or(-1).to_string()
                } else {
                    err
                }
            ),
        );
    }
    let runs: Vec<Value> = match serde_json::from_slice(&output.stdout) {
        Ok(v) => v,
        Err(e) => return (false, format!("gh_json_error:{e}")),
    };
    for run in runs {
        let wf = run.get("workflowName").and_then(Value::as_str).unwrap_or("");
        let status = run.get("status").and_then(Value::as_str).unwrap_or("");
        if wf == workflow && status == "completed" {
            let conclusion = run
                .get("conclusion")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let id = run
                .get("databaseId")
                .and_then(Value::as_i64)
                .map(|n| n.to_string())
                .unwrap_or_else(|| "?".to_string());
            return (conclusion == "success", format!("{conclusion} (run {id})"));
        }
    }
    (false, "no_completed_run".to_string())
}

pub fn clear_fixed_ci_emails_with<F, M>(
    msgs: &[BTreeMap<String, String>],
    dry_run: bool,
    mut check_fn: F,
    mut mark_fn: M,
) -> Result<Value>
where
    F: FnMut(&str, &str, &str) -> (bool, String),
    M: FnMut(&[String]) -> Result<usize>,
{
    if msgs.is_empty() {
        return Ok(serde_json::json!({
            "unread": 0,
            "dry_run": dry_run,
            "would_mark_read": 0,
            "marked_read": 0,
            "unparsed": [],
            "checked": [],
        }));
    }
    let mut grouped: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    let mut unparsed: Vec<String> = Vec::new();
    for msg in msgs {
        let subj = msg.get("subject").map(String::as_str).unwrap_or("");
        let Some((repo, workflow, branch)) = parse_ci_failure_subject(subj) else {
            unparsed.push(subj.to_string());
            continue;
        };
        let entry = grouped.entry((repo, workflow, branch)).or_default();
        if let Some(id) = msg.get("id").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            entry.push(id.to_string());
        }
    }

    let mut to_mark: Vec<String> = Vec::new();
    let mut checked: Vec<Value> = Vec::with_capacity(grouped.len());
    for ((repo, workflow, branch), ids) in grouped {
        let (fixed, detail) = check_fn(&repo, &workflow, &branch);
        checked.push(serde_json::json!({
            "repo": repo,
            "workflow": workflow,
            "branch": branch,
            "count": ids.len(),
            "fixed": fixed,
            "detail": detail,
        }));
        if fixed {
            to_mark.extend(ids);
        }
    }

    let marked_read = if !to_mark.is_empty() && !dry_run {
        mark_fn(&to_mark)?
    } else {
        0
    };

    Ok(serde_json::json!({
        "unread": msgs.len(),
        "dry_run": dry_run,
        "would_mark_read": to_mark.len(),
        "marked_read": marked_read,
        "unparsed": unparsed,
        "checked": checked,
    }))
}

pub fn clear_fixed_ci_emails(
    client: &GmailClient,
    limit: u32,
    dry_run: bool,
    user_id: &str,
) -> Result<Value> {
    let msgs = client.list_messages("is:unread \"Run failed\"", limit, user_id)?;
    clear_fixed_ci_emails_with(
        &msgs,
        dry_run,
        is_github_workflow_fixed,
        |ids| client.mark_messages_read(ids, user_id),
    )
}

fn summarize_full_api_message(msg: &Message) -> BTreeMap<String, String> {
    let mut out = summarize_api_message(msg);
    let (body, body_format) = msg
        .payload
        .as_ref()
        .map(extract_gmail_body)
        .unwrap_or_default();
    out.insert("body".into(), body);
    out.insert("body_format".into(), body_format);
    out
}

fn part_charset(part: &MessagePart) -> Option<String> {
    let headers = part.headers.as_ref()?;
    for h in headers {
        if h.name.as_deref().unwrap_or("").eq_ignore_ascii_case("Content-Type") {
            let v = h.value.clone().unwrap_or_default();
            for seg in v.split(';') {
                let seg = seg.trim();
                if let Some((k, val)) = seg.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("charset") {
                        return Some(val.trim().trim_matches('"').to_string());
                    }
                }
            }
        }
    }
    None
}

fn decode_part_bytes(part: &MessagePart, bytes: &[u8]) -> Option<String> {
    if let Some(label) = part_charset(part) {
        if let Some(enc) = encoding_rs::Encoding::for_label(label.as_bytes()) {
            return Some(enc.decode(bytes).0.into_owned());
        }
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn collect_text_parts(part: &MessagePart, plain: &mut Vec<String>, html: &mut Vec<String>) {
    let mime = part.mime_type.as_deref().unwrap_or("");
    let is_attachment = part
        .filename
        .as_deref()
        .map(|f| !f.is_empty())
        .unwrap_or(false)
        || part
            .body
            .as_ref()
            .map(|b| b.attachment_id.is_some())
            .unwrap_or(false);
    if !is_attachment && (mime == "text/plain" || mime == "text/html") {
        if let Some(bytes) = part.body.as_ref().and_then(|b| b.data.as_deref()) {
            if !bytes.is_empty() {
                if let Some(text) = decode_part_bytes(part, bytes) {
                    if mime == "text/plain" {
                        plain.push(text);
                    } else {
                        html.push(text);
                    }
                }
            }
        }
    }
    if let Some(children) = &part.parts {
        for child in children {
            collect_text_parts(child, plain, html);
        }
    }
}

/// Best-effort body extraction: first-class format-tagged decoded text.
/// Plain parts win over html; attachments are skipped. Returns
/// `(body, "plain" | "html" | "")`.
fn extract_gmail_body(payload: &MessagePart) -> (String, String) {
    let (mut plain, mut html) = (Vec::new(), Vec::new());
    collect_text_parts(payload, &mut plain, &mut html);
    if !plain.is_empty() {
        (plain.join("\n"), "plain".to_string())
    } else if !html.is_empty() {
        (html.join("\n"), "html".to_string())
    } else {
        (String::new(), String::new())
    }
}

fn summarize_api_message(msg: &Message) -> BTreeMap<String, String> {
    let headers: Vec<(String, String)> = msg
        .payload
        .as_ref()
        .and_then(|p| p.headers.as_ref())
        .map(|hs| {
            hs.iter()
                .map(|h| {
                    (
                        h.name.clone().unwrap_or_default(),
                        h.value.clone().unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let mut out = BTreeMap::new();
    out.insert("id".into(), msg.id.clone().unwrap_or_default());
    out.insert("threadId".into(), msg.thread_id.clone().unwrap_or_default());
    out.insert("from".into(), extract_header(&headers, "From"));
    out.insert("to".into(), extract_header(&headers, "To"));
    out.insert("cc".into(), extract_header(&headers, "Cc"));
    out.insert("subject".into(), extract_header(&headers, "Subject"));
    out.insert("date".into(), extract_header(&headers, "Date"));
    out.insert("message_id".into(), extract_header(&headers, "Message-ID"));
    out.insert("references".into(), extract_header(&headers, "References"));
    out.insert("list_id".into(), extract_header(&headers, "List-Id"));
    out.insert("snippet".into(), msg.snippet.clone().unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gmail_helpers_and_markdown_html() {
        assert_eq!(normalize_reply_subject("New tools"), "Re: New tools");
        assert_eq!(normalize_reply_subject("Re: New tools"), "Re: New tools");
        assert_eq!(
            merge_references("<a@x> <b@x>", "<b@x>"),
            "<a@x> <b@x>"
        );
        let html = markdown_to_gmail_html("- **प्रथमः** पक्षः\n\n> उद्धरणम्", "large");
        assert!(html.contains("font-size: large;"));
        assert!(html.contains("<strong>प्रथमः</strong>"));
        assert!(html.contains("<ul style="));
        assert!(html.contains("<blockquote style="));
        assert!(!html.contains("**"));
    }

    #[test]
    fn test_built_payload_and_attribution() {
        let attr = prepend_agent_attribution("Body", "Gemini 4 Hydrogen", "send").unwrap();
        assert!(attr.starts_with("Sent by Gemini 4 Hydrogen on behest of vishvAsa's prompt - {send}\n\nBody"));
        assert!(format_agent_attribution("OpenCode", "x").is_err());

        let mut parent = BTreeMap::new();
        parent.insert("threadId".into(), "thr-1".into());
        parent.insert("subject".into(), "वेदाः".into());
        parent.insert("message_id".into(), "<p1@mail>".into());
        let built = build_message_payload(
            "list@example.com",
            None,
            "Namaste",
            None,
            None,
            Some(&parent),
            None,
            true,
            "large",
        )
        .unwrap();
        assert_eq!(built.subject, "Re: वेदाः");
        assert_eq!(built.thread_id.as_deref(), Some("thr-1"));
        let decoded = String::from_utf8(B64_URL.decode(&built.raw).unwrap()).unwrap();
        assert!(decoded.contains("multipart/alternative"));
        assert!(decoded.contains("In-Reply-To: <p1@mail>"));
    }

    #[test]
    fn test_extract_gmail_body_prefers_plain_and_skips_attachments() {
        use google_gmail1::api::{MessagePartBody, MessagePartHeader};
        let attach = MessagePart {
            mime_type: Some("text/plain".into()),
            filename: Some("note.txt".into()),
            body: Some(MessagePartBody {
                data: Some(b"IGNORE".to_vec()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let html_part = MessagePart {
            mime_type: Some("text/html".into()),
            body: Some(MessagePartBody {
                data: Some("<p>नमस्ते</p>".as_bytes().to_vec()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let plain_part = MessagePart {
            mime_type: Some("text/plain".into()),
            headers: Some(vec![MessagePartHeader {
                name: Some("Content-Type".into()),
                value: Some("text/plain; charset=\"utf-8\"".into()),
            }]),
            body: Some(MessagePartBody {
                data: Some("नमस्ते plain".as_bytes().to_vec()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let multi = MessagePart {
            mime_type: Some("multipart/alternative".into()),
            parts: Some(vec![attach.clone(), html_part.clone(), plain_part]),
            ..Default::default()
        };
        let (b, fmt) = extract_gmail_body(&multi);
        assert_eq!(fmt, "plain");
        assert_eq!(b, "नमस्ते plain");

        let html_only = MessagePart {
            mime_type: Some("multipart/mixed".into()),
            parts: Some(vec![attach, html_part]),
            ..Default::default()
        };
        let (b2, fmt2) = extract_gmail_body(&html_only);
        assert_eq!(fmt2, "html");
        assert_eq!(b2, "<p>नमस्ते</p>");
    }

    #[test]
    fn test_parse_ci_failure_subject_and_clear_fixed_ci_emails() {
        assert_eq!(
            parse_ci_failure_subject("[sanskrit-coders/doc_curation] Run failed: Rust CI - master (8ac9430)"),
            Some(("sanskrit-coders/doc_curation".into(), "Rust CI".into(), "master".into()))
        );
        assert_eq!(
            parse_ci_failure_subject("[vishvAsa/rahaShTippanyaH] Run failed: Build Hugo site - content (4a1581a)"),
            Some(("vishvAsa/rahaShTippanyaH".into(), "Build Hugo site".into(), "content".into()))
        );
        assert_eq!(parse_ci_failure_subject("Re: unrelated"), None);

        let msgs = vec![
            BTreeMap::from([
                ("id".into(), "m1".into()),
                ("subject".into(), "[sanskrit-coders/doc_curation] Run failed: Rust CI - master (8ac9430)".into()),
            ]),
            BTreeMap::from([
                ("id".into(), "m2".into()),
                ("subject".into(), "[sanskrit-coders/doc_curation] Run failed: Rust CI - master (75fe04c)".into()),
            ]),
            BTreeMap::from([
                ("id".into(), "m3".into()),
                ("subject".into(), "[indic-transliteration/manipravaalifier] Run failed: CI - main (beb2365)".into()),
            ]),
            BTreeMap::from([
                ("id".into(), "m4".into()),
                ("subject".into(), "Unrelated Run failed notice".into()),
            ]),
        ];

        let mut check_calls = 0usize;
        let mut marked_ids: Vec<String> = Vec::new();
        let dry = clear_fixed_ci_emails_with(
            &msgs,
            true,
            |repo, wf, br| {
                check_calls += 1;
                (repo == "sanskrit-coders/doc_curation" && wf == "Rust CI" && br == "master", "ok".into())
            },
            |ids| {
                marked_ids.extend(ids.iter().cloned());
                Ok(ids.len())
            },
        )
        .unwrap();
        assert_eq!(check_calls, 2);
        assert_eq!(dry["would_mark_read"], 2);
        assert_eq!(dry["marked_read"], 0);
        assert!(marked_ids.is_empty());

        let live = clear_fixed_ci_emails_with(
            &msgs,
            false,
            |repo, _, _| (repo == "sanskrit-coders/doc_curation", "success".into()),
            |ids| {
                marked_ids.extend(ids.iter().cloned());
                Ok(ids.len())
            },
        )
        .unwrap();
        assert_eq!(live["would_mark_read"], 2);
        assert_eq!(live["marked_read"], 2);
        assert_eq!(marked_ids, vec!["m1", "m2"]);
        assert_eq!(live["unparsed"], serde_json::json!(["Unrelated Run failed notice"]));
    }
}
