"""Gmail API helper for reading threads and sending replies via OAuth 2.0."""

from __future__ import annotations

import argparse
import base64
from email.message import EmailMessage
import html as html_lib
import json
import os
from pathlib import Path
import re
import sys
import time
from typing import TYPE_CHECKING, Callable, Iterable, Mapping, Sequence, TypeVar

if TYPE_CHECKING:
    from google.oauth2.credentials import Credentials

DEFAULT_GOOGLE_KEY = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/ocr_app_oauth.json"
)
DEFAULT_SCOPES = (
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://www.googleapis.com/auth/gmail.send",
)
_METADATA_HEADERS = (
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "References",
    "List-Id",
)


def default_google_key() -> str:
    """Resolve the OAuth client-secrets JSON path from env or default sysconf location."""
    return os.path.expanduser(os.environ.get("GMAIL_OAUTH_CLIENT", "").strip() or DEFAULT_GOOGLE_KEY)


def default_token_file(google_key: str | os.PathLike[str] | None = None) -> str:
    """Resolve the Gmail OAuth user-token JSON path beside `google_key` or via `GMAIL_TOKEN_PATH`."""
    override = os.environ.get("GMAIL_TOKEN_PATH", "").strip()
    if override:
        return os.path.expanduser(override)
    key_path = os.path.expanduser(str(google_key or default_google_key()))
    return os.path.join(os.path.dirname(os.path.abspath(key_path)), "gmail_tokens.json")


def load_credentials(
    google_key: str | os.PathLike[str] | None = None,
    token_file: str | os.PathLike[str] | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    interactive: bool = True,
    oauth_timeout_seconds: int | None = 120,
) -> Credentials:
    """Load, refresh, or interactively authorize Gmail OAuth credentials."""
    from google.auth.transport.requests import Request
    from google.oauth2.credentials import Credentials

    key_path = os.path.expanduser(str(google_key or default_google_key()))
    tok_path = os.path.expanduser(str(token_file or default_token_file(key_path)))
    req_scopes = list(scopes)

    creds: Credentials | None = None
    if os.path.exists(tok_path):
        creds = Credentials.from_authorized_user_file(tok_path, req_scopes)
        if hasattr(creds, "has_scopes") and not creds.has_scopes(req_scopes):
            creds = None

    if creds and creds.valid:
        return creds

    if creds and creds.expired and creds.refresh_token:
        creds.refresh(Request())
        _write_token_file(tok_path, creds)
        return creds

    if not interactive:
        raise RuntimeError(
            f"Valid Gmail OAuth credentials not found at {tok_path}. Run auth interactively first."
        )
    if not os.path.exists(key_path):
        raise FileNotFoundError(f"Google OAuth client-secrets file not found: {key_path}")

    from google_auth_oauthlib.flow import InstalledAppFlow
    flow = InstalledAppFlow.from_client_secrets_file(key_path, req_scopes)
    creds = flow.run_local_server(port=0, timeout_seconds=oauth_timeout_seconds)
    _write_token_file(tok_path, creds)
    return creds


def build_service(
    google_key: str | os.PathLike[str] | None = None,
    token_file: str | os.PathLike[str] | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    interactive: bool = True,
):
    """Build an authenticated Gmail v1 API client."""
    creds = load_credentials(
        google_key=google_key,
        token_file=token_file,
        scopes=scopes,
        interactive=interactive,
    )
    from googleapiclient.discovery import build
    return build("gmail", "v1", credentials=creds, cache_discovery=False)


def extract_header(headers: Iterable[Mapping[str, str]], name: str) -> str:
    """Return the first matching MIME header value (case-insensitive), or empty string."""
    target = name.lower()
    for item in headers or ():
        if str(item.get("name", "")).lower() == target:
            return str(item.get("value", "")).strip()
    return ""


def normalize_reply_subject(subject: str) -> str:
    """Ensure a reply subject begins cleanly with a single `Re: ` prefix."""
    cleaned = (subject or "").strip()
    if not cleaned:
        return "Re:"
    if cleaned.lower().startswith("re:"):
        return cleaned
    return f"Re: {cleaned}"


def merge_references(existing_references: str, parent_message_id: str) -> str:
    """Append `parent_message_id` onto an existing RFC `References` header without duplicates."""
    tokens = [tok for tok in (existing_references or "").split() if tok]
    parent = (parent_message_id or "").strip()
    if parent and parent not in tokens:
        tokens.append(parent)
    return " ".join(tokens)


KNOWN_HARNESS_NAMES = frozenset({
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
})


def format_agent_attribution(llm_name: str, prompt: str) -> str:
    """Format the mandatory attribution line prepended to agent-sent emails."""
    clean_llm = " ".join((llm_name or "").split())
    clean_prompt = " ".join((prompt or "").split())
    if not clean_llm or not clean_prompt:
        raise ValueError("Both llm_name and prompt are required for agent email attribution.")
    if clean_llm.casefold() in KNOWN_HARNESS_NAMES:
        raise ValueError(
            f"{clean_llm!r} is a harness/client name, not an underlying LLM model name "
            "(use e.g. 'Gemini 4 Hydrogen', 'Claude Opus 4.6', 'GPT-5.4')."
        )
    return f"Sent by {clean_llm} on behest of vishvAsa's prompt - {{{clean_prompt}}}"


def prepend_agent_attribution(body: str, llm_name: str, prompt: str) -> str:
    """Prepend the attribution line to `body` unless it already begins with one."""
    header = format_agent_attribution(llm_name, prompt)
    clean_llm = " ".join(llm_name.split())
    stripped = (body or "").lstrip("\n")
    if stripped.startswith(f"Sent by {clean_llm} on behest of vishvAsa's prompt - "):
        return body
    return f"{header}\n\n{stripped}" if stripped else f"{header}\n"


def prepend_review_header(
    body: str,
    *,
    confidence: str = "",
    open_question: str = "",
    bold: bool = True,
) -> str:
    """Prepend a concise `Confidence: ... | Open question: ...` metadata line before `body`."""
    parts = []
    clean_conf = " ".join((confidence or "").split())
    clean_q = " ".join((open_question or "").split())
    if clean_conf:
        parts.append(f"**Confidence:** {clean_conf}" if bold else f"Confidence: {clean_conf}")
    if clean_q:
        parts.append(f"**Open question:** {clean_q}" if bold else f"Open question: {clean_q}")
    if not parts:
        return body
    line = " | ".join(parts)
    plain_line = line.replace("**", "")
    stripped = (body or "").lstrip("\n")
    if stripped.startswith(line) or stripped.startswith(plain_line):
        return body
    return f"{line}\n\n{stripped}" if stripped else f"{line}\n"


DEFAULT_GMAIL_FONT_SIZE = "large"


def _apply_gmail_inline_styles(html_fragment: str, *, font_size: str = DEFAULT_GMAIL_FONT_SIZE) -> str:
    """Inject inline styles onto common HTML tags so Gmail preserves large font and clean blocks."""
    fs = font_size.strip() or DEFAULT_GMAIL_FONT_SIZE
    # Style inline <code> first (before <pre> gets style=), keeping Indic sans-serif font
    styled = re.sub(
        r"(?<!<pre>)<code(?=[>\s])(?![^>]*\bstyle=)",
        '<code style="font-family: inherit; background: #f3f4f6; padding: 1px 4px; border-radius: 3px;"',
        html_fragment,
    )
    tag_styles = (
        ("p", f"margin: 0 0 0.75em 0; font-size: {fs};"),
        ("ul", f"margin: 0 0 0.75em 0; padding-left: 1.5em; font-size: {fs};"),
        ("ol", f"margin: 0 0 0.75em 0; padding-left: 1.5em; font-size: {fs};"),
        ("li", f"margin: 0.25em 0; font-size: {fs};"),
        (
            "blockquote",
            f"margin: 0.5em 0 0.75em 0.5em; padding: 0.25em 0 0.25em 0.8em; "
            f"border-left: 3px solid #cbd5e1; color: #334155; font-size: {fs};",
        ),
        ("h1", "margin: 0.8em 0 0.4em 0; font-size: x-large; font-weight: bold;"),
        ("h2", "margin: 0.8em 0 0.4em 0; font-size: x-large; font-weight: bold;"),
        ("h3", f"margin: 0.7em 0 0.35em 0; font-size: {fs}; font-weight: bold;"),
        ("table", f"border-collapse: collapse; margin: 0.5em 0 0.75em 0; font-size: {fs};"),
        ("th", f"border: 1px solid #cbd5e1; padding: 4px 8px; text-align: left; font-size: {fs};"),
        ("td", f"border: 1px solid #cbd5e1; padding: 4px 8px; font-size: {fs};"),
        (
            "pre",
            "background: #f3f4f6; padding: 8px 12px; border-radius: 4px; "
            "overflow-x: auto; font-size: medium;",
        ),
    )
    for tag, style in tag_styles:
        styled = re.sub(
            rf"<{tag}(?=[>\s])(?![^>]*\bstyle=)",
            f'<{tag} style="{style}"',
            styled,
        )
    return styled


def _fallback_markdown_to_html(md_text: str) -> str:
    """Zero-dependency Markdown subset fallback (bold, italic, inline code, blockquotes, paragraphs)."""
    blocks = re.split(r"\n{2,}", (md_text or "").strip())
    out: list[str] = []
    for block in blocks:
        if not block.strip():
            continue
        escaped = html_lib.escape(block)
        escaped = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", escaped, flags=re.DOTALL)
        escaped = re.sub(r"(?<!\*)\*(?!\*)(.+?)(?<!\*)\*(?!\*)", r"<em>\1</em>", escaped, flags=re.DOTALL)
        escaped = re.sub(r"`([^`]+)`", r"<code>\1</code>", escaped)
        lines = escaped.splitlines()
        if all(line.startswith("&gt;") for line in lines):
            inner = "<br>\n".join(re.sub(r"^&gt;\s?", "", line) for line in lines)
            out.append(f"<blockquote><p>{inner}</p></blockquote>")
        else:
            out.append(f"<p>{'<br>\\n'.join(lines)}</p>")
    return "\n".join(out)


def markdown_to_gmail_html(
    md_text: str,
    *,
    font_size: str = DEFAULT_GMAIL_FONT_SIZE,
) -> str:
    """Render Markdown (`**bold**`, `*italic*`, lists, blockquotes, tables) to Gmail-styled HTML.

    Defaults to Gmail's `large` font size with inline CSS so Gmail web, mobile, and Google Groups
    display bold formatting and large text reliably instead of raw Markdown syntax.
    """
    text = md_text or ""
    try:
        from markdown_it import MarkdownIt

        md = MarkdownIt("commonmark", {"breaks": True, "html": False}).enable(
            ["table", "strikethrough"]
        )
        fragment = md.render(text)
    except ImportError:
        fragment = _fallback_markdown_to_html(text)

    styled = _apply_gmail_inline_styles(fragment, font_size=font_size)
    fs = font_size.strip() or DEFAULT_GMAIL_FONT_SIZE
    return (
        f'<div dir="auto" style="font-family: sans-serif; font-size: {fs}; '
        f'line-height: 1.5; color: #222222;">\n{styled}\n</div>'
    )


_T = TypeVar("_T")


def is_rate_limit_error(exc: BaseException) -> bool:
    """Return True when an exception indicates a Gmail API 403/429 rate-limit error."""
    err = str(exc)
    return (
        "rateLimitExceeded" in err
        or "userRateLimitExceeded" in err
        or "HttpError 429" in err
        or " 429 " in err
        or ("HttpError 403" in err and "quota" in err.lower())
    )


def call_with_backoff(
    fn: Callable[[], _T],
    *,
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> _T:
    """Call `fn()` with linear/exponential backoff on Gmail API rate-limit errors."""
    for attempt in range(1, max(1, max_retries) + 1):
        try:
            return fn()
        except Exception as exc:
            if attempt < max_retries and is_rate_limit_error(exc):
                sleep_fn(base_backoff_seconds * attempt)
                continue
            raise
    raise AssertionError("unreachable")


def extract_group_addresses(
    messages: Iterable[Mapping[str, str]],
    *,
    domain: str = "googlegroups.com",
    exclude_substrings: Sequence[str] = ("bvparishat",),
) -> list[str]:
    """Extract unique mailing-list addresses (e.g. `@googlegroups.com`) across thread messages."""
    pattern = re.compile(rf"[\w.+-]+@{re.escape(domain)}", re.IGNORECASE)
    excludes = tuple(s.lower() for s in exclude_substrings if s)
    found: list[str] = []
    seen: set[str] = set()
    for msg in messages:
        blob = f"{msg.get('to', '')} {msg.get('cc', '')}"
        for addr in pattern.findall(blob):
            low = addr.lower()
            if any(ex in low for ex in excludes):
                continue
            if low not in seen:
                seen.add(low)
                found.append(addr)
    return found


def pick_reply_parent(
    messages: Sequence[Mapping[str, str]],
    *,
    preferred_recipient: str | None = None,
) -> tuple[dict[str, str], bool]:
    """Choose the best parent message for `In-Reply-To` in a thread.

    When `preferred_recipient` is set (e.g. `shabda-shastram`), prefers the latest message
    addressed to that list (in `to`, `cc`, or `list_id`) with a `message_id`, avoiding
    broken threading when later private/off-list replies exist in Gmail.

    Returns `(parent_message_dict, had_later_offlist_message)`.
    """
    if not messages:
        raise ValueError("Cannot pick reply parent from an empty message list.")
    if preferred_recipient:
        needle = preferred_recipient.lower()
        preferred = [
            (idx, msg)
            for idx, msg in enumerate(messages)
            if msg.get("message_id")
            and needle in f"{msg.get('to', '')} {msg.get('cc', '')} {msg.get('list_id', '')}".lower()
        ]
        if preferred:
            idx, msg = preferred[-1]
            return dict(msg), (idx < len(messages) - 1)
    with_id = [(idx, msg) for idx, msg in enumerate(messages) if msg.get("message_id")]
    if with_id:
        idx, msg = with_id[-1]
        return dict(msg), (idx < len(messages) - 1)
    return dict(messages[-1]), False


def summarize_message(msg: Mapping[str, object]) -> dict[str, str]:
    """Convert a Gmail `users.messages.get(format='metadata')` response into compact metadata."""
    payload = msg.get("payload") or {}
    headers = payload.get("headers", ()) if isinstance(payload, Mapping) else ()
    return {
        "id": str(msg.get("id", "")),
        "threadId": str(msg.get("threadId", "")),
        "from": extract_header(headers, "From"),
        "to": extract_header(headers, "To"),
        "cc": extract_header(headers, "Cc"),
        "subject": extract_header(headers, "Subject"),
        "date": extract_header(headers, "Date"),
        "message_id": extract_header(headers, "Message-ID"),
        "references": extract_header(headers, "References"),
        "list_id": extract_header(headers, "List-Id"),
        "snippet": str(msg.get("snippet", "")),
    }


def list_messages(
    service,
    query: str,
    max_results: int = 5,
    user_id: str = "me",
) -> list[dict[str, str]]:
    """List matching Gmail messages (newest first) with threading headers."""
    resp = (
        service.users()
        .messages()
        .list(userId=user_id, q=query, maxResults=max_results)
        .execute()
    )
    items = resp.get("messages") or []
    results: list[dict[str, str]] = []
    for item in items:
        detail = (
            service.users()
            .messages()
            .get(
                userId=user_id,
                id=item["id"],
                format="metadata",
                metadataHeaders=list(_METADATA_HEADERS),
            )
            .execute()
        )
        results.append(summarize_message(detail))
    return results


def find_latest_message(service, query: str, user_id: str = "me") -> dict[str, str] | None:
    """Return metadata for the most recent Gmail message matching `query`, if any."""
    matches = list_messages(service, query=query, max_results=1, user_id=user_id)
    return matches[0] if matches else None


def list_threads(
    service,
    query: str,
    *,
    max_results: int | None = None,
    user_id: str = "me",
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> list[dict[str, str]]:
    """List all Gmail threads matching `query` (paginating through `nextPageToken`)."""
    threads: list[dict[str, str]] = []
    page_token: str | None = None
    while True:
        page_size = 500
        if max_results is not None:
            remaining = max_results - len(threads)
            if remaining <= 0:
                break
            page_size = min(500, remaining)
        kwargs: dict[str, object] = {"userId": user_id, "q": query, "maxResults": page_size}
        if page_token:
            kwargs["pageToken"] = page_token
        resp = call_with_backoff(
            lambda kw=kwargs: service.users().threads().list(**kw).execute(),
            max_retries=max_retries,
            base_backoff_seconds=base_backoff_seconds,
            sleep_fn=sleep_fn,
        )
        for item in resp.get("threads") or ():
            threads.append(
                {
                    "id": str(item.get("id", "")),
                    "snippet": str(item.get("snippet", "")),
                    "historyId": str(item.get("historyId", "")),
                }
            )
            if max_results is not None and len(threads) >= max_results:
                return threads
        page_token = resp.get("nextPageToken")
        if not page_token:
            break
    return threads


def get_thread_messages(
    service,
    thread_id: str,
    *,
    user_id: str = "me",
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> list[dict[str, str]]:
    """Fetch metadata for every message in a Gmail thread with automatic rate-limit backoff."""
    detail = call_with_backoff(
        lambda: service.users()
        .threads()
        .get(
            userId=user_id,
            id=thread_id,
            format="metadata",
            metadataHeaders=list(_METADATA_HEADERS),
        )
        .execute(),
        max_retries=max_retries,
        base_backoff_seconds=base_backoff_seconds,
        sleep_fn=sleep_fn,
    )
    return [summarize_message(m) for m in detail.get("messages") or ()]


def build_message_payload(
    to: str | Sequence[str],
    subject: str | None,
    body: str,
    cc: str | Sequence[str] | None = None,
    bcc: str | Sequence[str] | None = None,
    reply_to: Mapping[str, str] | None = None,
    html_body: str | None = None,
    markdown_html: bool = False,
    font_size: str = DEFAULT_GMAIL_FONT_SIZE,
) -> tuple[EmailMessage, dict[str, str]]:
    """Build an RFC-2822 `EmailMessage` and Gmail API send payload (supporting threaded replies)."""
    resolved_subject = (subject or "").strip()
    if reply_to and not resolved_subject:
        resolved_subject = normalize_reply_subject(reply_to.get("subject", ""))
    if not resolved_subject:
        raise ValueError("A non-empty email subject (or reply_to message) is required.")

    msg = EmailMessage()
    msg["To"] = _format_addresses(to)
    if cc:
        msg["Cc"] = _format_addresses(cc)
    if bcc:
        msg["Bcc"] = _format_addresses(bcc)
    msg["Subject"] = resolved_subject

    if reply_to:
        parent_id = (reply_to.get("message_id") or "").strip()
        if parent_id:
            msg["In-Reply-To"] = parent_id
            refs = merge_references(reply_to.get("references", ""), parent_id)
            if refs:
                msg["References"] = refs

    resolved_html = html_body
    if resolved_html is None and markdown_html:
        resolved_html = markdown_to_gmail_html(body, font_size=font_size)

    msg.set_content(body, subtype="plain", charset="utf-8")
    if resolved_html:
        msg.add_alternative(resolved_html, subtype="html", charset="utf-8")

    raw = base64.urlsafe_b64encode(msg.as_bytes()).decode("ascii")
    payload: dict[str, str] = {"raw": raw}
    if reply_to and reply_to.get("threadId"):
        payload["threadId"] = reply_to["threadId"]
    return msg, payload


def send_email(
    service,
    to: str | Sequence[str],
    body: str,
    subject: str | None = None,
    cc: str | Sequence[str] | None = None,
    bcc: str | Sequence[str] | None = None,
    reply_to: Mapping[str, str] | None = None,
    html_body: str | None = None,
    markdown_html: bool = True,
    font_size: str = DEFAULT_GMAIL_FONT_SIZE,
    user_id: str = "me",
) -> dict[str, object]:
    """Send an email (or threaded reply) using an authenticated Gmail API service.

    Renders Markdown `body` to Gmail large-font HTML (`multipart/alternative`) by default
    unless `markdown_html=False` or an explicit `html_body` is supplied.
    """
    _, payload = build_message_payload(
        to=to,
        subject=subject,
        body=body,
        cc=cc,
        bcc=bcc,
        reply_to=reply_to,
        html_body=html_body,
        markdown_html=markdown_html,
        font_size=font_size,
    )
    return service.users().messages().send(userId=user_id, body=payload).execute()


def send_email_with_retry(
    service,
    to: str | Sequence[str],
    body: str,
    subject: str | None = None,
    cc: str | Sequence[str] | None = None,
    bcc: str | Sequence[str] | None = None,
    reply_to: Mapping[str, str] | None = None,
    html_body: str | None = None,
    markdown_html: bool = True,
    font_size: str = DEFAULT_GMAIL_FONT_SIZE,
    user_id: str = "me",
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> dict[str, object]:
    """Send an email via Gmail API with automatic backoff on 403/429 rate-limit errors."""
    return call_with_backoff(
        lambda: send_email(
            service,
            to=to,
            body=body,
            subject=subject,
            cc=cc,
            bcc=bcc,
            reply_to=reply_to,
            html_body=html_body,
            markdown_html=markdown_html,
            font_size=font_size,
            user_id=user_id,
        ),
        max_retries=max_retries,
        base_backoff_seconds=base_backoff_seconds,
        sleep_fn=sleep_fn,
    )


def resolve_manifest_recipients(
    draft: Mapping[str, object],
    *,
    recipient_mode: str = "list-only",
    self_email: str | None = None,
    excluded_groups: Sequence[str] = ("bvparishat",),
) -> tuple[list[str], list[str] | None]:
    """Resolve `(to_list, cc_list)` for a reply-manifest entry under the chosen policy."""
    excludes = tuple(x.lower() for x in excluded_groups if x)
    if recipient_mode == "self-only":
        if not self_email:
            raise ValueError("self_email is required when recipient_mode='self-only'.")
        return [self_email], None
    primary_to = draft.get("to")
    if isinstance(primary_to, str):
        to_list = [primary_to]
    elif isinstance(primary_to, Sequence):
        to_list = [str(x) for x in primary_to if x]
    else:
        raise ValueError(f"Draft {draft.get('id')} is missing a valid 'to' field.")
    to_list = [a for a in to_list if not any(ex in a.lower() for ex in excludes)]
    if not to_list:
        raise ValueError(f"Draft {draft.get('id')} has no remaining 'to' recipients after exclusions.")
    if recipient_mode == "list-only":
        return to_list, None
    if recipient_mode == "preserve-groups":
        others = [
            str(g)
            for g in (draft.get("other_groups") or ())
            if g and not any(ex in str(g).lower() for ex in excludes)
        ]
        return to_list, (others or None)
    raise ValueError(f"Unknown recipient_mode: {recipient_mode!r}")


def send_manifest(
    manifest_path: str | os.PathLike[str],
    *,
    execute: bool = False,
    recipient_mode: str = "list-only",
    only: Iterable[str] | None = None,
    skip: Iterable[str] | None = None,
    include_duplicates: bool = False,
    delay_seconds: float = 6.0,
    sent_log_path: str | os.PathLike[str] | None = None,
    self_email: str | None = None,
    excluded_groups: Sequence[str] = ("bvparishat",),
    markdown_html: bool = True,
    font_size: str = DEFAULT_GMAIL_FONT_SIZE,
    service=None,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> list[dict[str, object]]:
    """Dry-run validate or rate-limited live-send drafts listed in a JSON reply manifest.

    Defaults to dry-run (`execute=False`). When `execute=True`, persists sent message IDs
    to `sent_log_path` after each send so interrupted batches resume cleanly without duplicates.
    """
    mpath = Path(manifest_path)
    manifest = json.loads(mpath.read_text(encoding="utf-8"))
    queue = list(manifest.get("drafts") or ())
    if include_duplicates:
        queue.extend(manifest.get("optional_duplicates") or ())

    only_set = {x.strip().upper() for x in (only or ()) if x and x.strip()}
    skip_set = {x.strip().upper() for x in (skip or ()) if x and x.strip()}
    selected = [
        d for d in queue
        if (not only_set or str(d["id"]).upper() in only_set)
        and str(d["id"]).upper() not in skip_set
    ]

    log_path = Path(sent_log_path) if sent_log_path else mpath.with_name("sent_log.json")
    sent_log: dict[str, dict[str, object]] = (
        json.loads(log_path.read_text(encoding="utf-8")) if log_path.exists() else {}
    )
    if execute and service is None:
        service = build_service()

    results: list[dict[str, object]] = []
    for idx, draft in enumerate(selected, 1):
        did = str(draft["id"])
        if execute and did in sent_log:
            results.append({"id": did, "status": "already_sent", **sent_log[did]})
            continue

        body_file = draft.get("body_file")
        body = (
            Path(str(body_file)).read_text(encoding="utf-8")
            if body_file
            else str(draft.get("attributed_body") or "")
        )
        to_list, cc_list = resolve_manifest_recipients(
            draft,
            recipient_mode=recipient_mode,
            self_email=self_email,
            excluded_groups=excluded_groups,
        )
        reply_to = {
            "threadId": str(draft.get("threadId", "")),
            "message_id": str(draft.get("in_reply_to", "")),
            "references": str(draft.get("references", "")),
            "subject": str(draft.get("subject", "")),
        }

        if not execute:
            msg, payload = build_message_payload(
                to=to_list,
                cc=cc_list,
                subject=str(draft.get("subject") or ""),
                body=body,
                reply_to=reply_to,
                markdown_html=markdown_html,
                font_size=font_size,
            )
            results.append(
                {
                    "id": did,
                    "status": "dry_run",
                    "to": msg["To"],
                    "cc": msg.get("Cc", ""),
                    "subject": msg["Subject"],
                    "threadId": payload.get("threadId", ""),
                    "html": markdown_html,
                    "font_size": font_size if markdown_html else None,
                    "raw_bytes": len(payload["raw"]),
                }
            )
            continue

        res = send_email_with_retry(
            service,
            to=to_list,
            cc=cc_list,
            subject=str(draft.get("subject") or ""),
            body=body,
            reply_to=reply_to,
            markdown_html=markdown_html,
            font_size=font_size,
            sleep_fn=sleep_fn,
        )
        entry: dict[str, object] = {
            "gmail_id": res.get("id"),
            "threadId": res.get("threadId"),
            "to": to_list,
            "cc": cc_list,
            "subject": draft.get("subject"),
            "rel": draft.get("rel"),
            "sent_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        }
        sent_log[did] = entry
        log_path.parent.mkdir(parents=True, exist_ok=True)
        log_path.write_text(json.dumps(sent_log, ensure_ascii=False, indent=2), encoding="utf-8")
        results.append({"id": did, "status": "sent", **entry})
        if idx < len(selected) and delay_seconds > 0:
            sleep_fn(delay_seconds)
    return results


def _format_addresses(addresses: str | Sequence[str]) -> str:
    if isinstance(addresses, str):
        return addresses.strip()
    return ", ".join(addr.strip() for addr in addresses if addr and addr.strip())


def _write_token_file(token_path: str, creds: Credentials) -> None:
    path = Path(token_path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(creds.to_json(), encoding="utf-8")
    try:
        os.chmod(path, 0o600)
    except OSError:
        pass


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Gmail API CLI backed by curation_utils.google.gmail")
    parser.add_argument("--google-key", default=None, help="Path to OAuth client-secrets JSON")
    parser.add_argument("--token-file", default=None, help="Path to OAuth token JSON cache")
    parser.add_argument("--no-interactive", action="store_true", help="Fail instead of opening browser OAuth")

    sub = parser.add_subparsers(dest="command", required=True)

    sub.add_parser("auth", help="Authorize/refresh credentials and verify Gmail profile")

    latest_p = sub.add_parser("latest", help="Show latest messages matching a Gmail search query")
    latest_p.add_argument("--q", required=True, help="Gmail search query")
    latest_p.add_argument("--limit", type=int, default=5, help="Maximum messages to display")

    send_p = sub.add_parser("send", help="Send a new email or reply under the latest matching thread")
    send_p.add_argument("--to", required=True, help="Recipient email address(es)")
    send_p.add_argument("--subject", default=None, help="Email subject (optional with --reply-query)")
    send_p.add_argument("--reply-query", default=None, help="Gmail query for parent thread to reply under")
    send_p.add_argument("--cc", default=None, help="CC address(es)")
    send_p.add_argument("--bcc", default=None, help="BCC address(es)")
    send_p.add_argument("--body-file", required=True, help="UTF-8 text file for body, or '-' for stdin")
    send_p.add_argument("--llm-name", default=None, help="Prepend agent attribution with underlying LLM model name")
    send_p.add_argument("--prompt", default=None, help="User prompt summary for agent attribution")
    send_p.add_argument(
        "--font-size",
        default=DEFAULT_GMAIL_FONT_SIZE,
        help="CSS font-size for rendered HTML email (default: 'large')",
    )
    send_p.add_argument(
        "--plain-only",
        action="store_true",
        help="Send plain text only instead of rendering Markdown to Gmail HTML",
    )
    send_p.add_argument("--dry-run", action="store_true", help="Preview message headers without sending")

    manifest_p = sub.add_parser(
        "send-manifest",
        help="Dry-run validate or rate-limited live-send a JSON reply manifest (defaults to dry-run)",
    )
    manifest_p.add_argument("manifest", help="Path to send_manifest.json")
    manifest_p.add_argument("--execute", action="store_true", help="Actually send emails (default is dry-run)")
    manifest_p.add_argument(
        "--recipient-mode",
        choices=("list-only", "preserve-groups", "self-only"),
        default="list-only",
    )
    manifest_p.add_argument("--self-email", default=None, help="Target email when --recipient-mode=self-only")
    manifest_p.add_argument("--only", default="", help="Comma-separated draft IDs to include (e.g. D01,D02)")
    manifest_p.add_argument("--skip", default="", help="Comma-separated draft IDs to skip")
    manifest_p.add_argument("--include-duplicates", action="store_true", help="Include optional_duplicates entries")
    manifest_p.add_argument("--delay", type=float, default=6.0, help="Delay in seconds between live sends")
    manifest_p.add_argument("--sent-log", default=None, help="Path to sent_log.json for resumable sending")
    manifest_p.add_argument(
        "--font-size",
        default=DEFAULT_GMAIL_FONT_SIZE,
        help="CSS font-size for rendered HTML emails (default: 'large')",
    )
    manifest_p.add_argument(
        "--plain-only",
        action="store_true",
        help="Send plain text only instead of rendering Markdown to Gmail HTML",
    )
    manifest_p.add_argument(
        "--exclude-group",
        action="append",
        default=None,
        help="Substring of mailing-list addresses to exclude (defaults to 'bvparishat')",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "send-manifest":
        service = (
            build_service(
                google_key=args.google_key,
                token_file=args.token_file,
                interactive=not args.no_interactive,
            )
            if args.execute
            else None
        )
        excluded = tuple(args.exclude_group) if args.exclude_group else ("bvparishat",)
        results = send_manifest(
            args.manifest,
            execute=args.execute,
            recipient_mode=args.recipient_mode,
            only=[x for x in args.only.split(",") if x.strip()] or None,
            skip=[x for x in args.skip.split(",") if x.strip()] or None,
            include_duplicates=args.include_duplicates,
            delay_seconds=args.delay,
            sent_log_path=args.sent_log,
            self_email=args.self_email,
            excluded_groups=excluded,
            markdown_html=not args.plain_only,
            font_size=args.font_size,
            service=service,
        )
        for idx, res in enumerate(results, 1):
            status = str(res["status"]).upper()
            fmt = f"HTML({args.font_size})" if not args.plain_only else "plain"
            print(
                f"[{status} {idx}/{len(results)}] {res['id']} | {fmt} | "
                f"To={res.get('to')} | Cc={res.get('cc', '')} | "
                f"Subj={res.get('subject')} | threadId={res.get('threadId')}"
            )
        return 0

    service = build_service(
        google_key=args.google_key,
        token_file=args.token_file,
        interactive=not args.no_interactive,
    )

    if args.command == "auth":
        profile = service.users().getProfile(userId="me").execute()
        print(
            f"Authenticated Gmail account: {profile.get('emailAddress')} "
            f"(token: {args.token_file or default_token_file(args.google_key)})"
        )
        return 0

    if args.command == "latest":
        msgs = list_messages(service, query=args.q, max_results=args.limit)
        if not msgs:
            print("No matching messages.")
            return 0
        for idx, item in enumerate(msgs, 1):
            print(
                f"[{idx}] threadId={item['threadId']} id={item['id']}\n"
                f"    Date: {item['date']}\n"
                f"    From: {item['from']}\n"
                f"    To: {item['to']}\n"
                f"    Subject: {item['subject']}\n"
                f"    Message-ID: {item['message_id']}\n"
                f"    Snippet: {item['snippet']}"
            )
        return 0

    if args.command == "send":
        body = sys.stdin.read() if args.body_file == "-" else Path(args.body_file).read_text(encoding="utf-8")
        if args.llm_name or args.prompt:
            body = prepend_agent_attribution(body, args.llm_name or "", args.prompt or "")
        parent = None
        if args.reply_query:
            parent = find_latest_message(service, query=args.reply_query)
            if not parent:
                raise RuntimeError(f"No matching parent message found for query: {args.reply_query}")
        msg, payload = build_message_payload(
            to=args.to,
            subject=args.subject,
            body=body,
            cc=args.cc,
            bcc=args.bcc,
            reply_to=parent,
            markdown_html=not args.plain_only,
            font_size=args.font_size,
        )
        if args.dry_run:
            print("=== DRY RUN (not sent) ===")
            print(f"To: {msg['To']}")
            if msg["Cc"]:
                print(f"Cc: {msg['Cc']}")
            print(f"Subject: {msg['Subject']}")
            print(f"Format: {'plain-only' if args.plain_only else f'HTML (font-size: {args.font_size}) + plain fallback'}")
            print(f"threadId: {payload.get('threadId', '<new thread>')}")
            print(f"In-Reply-To: {msg.get('In-Reply-To', '')}")
            print(f"References: {msg.get('References', '')}")
            print("---")
            print(body)
            return 0

        sent = service.users().messages().send(userId="me", body=payload).execute()
        print(f"Sent message id={sent.get('id')} threadId={sent.get('threadId')}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
