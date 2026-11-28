"""Gmail API helper for reading threads and sending replies via OAuth 2.0."""

from __future__ import annotations

import argparse
import base64
from email.message import EmailMessage
import os
from pathlib import Path
import sys
from typing import Iterable, Mapping, Sequence

from google.auth.transport.requests import Request
from google.oauth2.credentials import Credentials
from google_auth_oauthlib.flow import InstalledAppFlow
from googleapiclient.discovery import build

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


def build_message_payload(
    to: str | Sequence[str],
    subject: str | None,
    body: str,
    cc: str | Sequence[str] | None = None,
    bcc: str | Sequence[str] | None = None,
    reply_to: Mapping[str, str] | None = None,
    html_body: str | None = None,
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

    msg.set_content(body, subtype="plain", charset="utf-8")
    if html_body:
        msg.add_alternative(html_body, subtype="html", charset="utf-8")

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
    user_id: str = "me",
) -> dict[str, object]:
    """Send an email (or threaded reply) using an authenticated Gmail API service."""
    _, payload = build_message_payload(
        to=to,
        subject=subject,
        body=body,
        cc=cc,
        bcc=bcc,
        reply_to=reply_to,
        html_body=html_body,
    )
    return service.users().messages().send(userId=user_id, body=payload).execute()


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
    send_p.add_argument("--dry-run", action="store_true", help="Preview message headers without sending")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)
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
        )
        if args.dry_run:
            print("=== DRY RUN (not sent) ===")
            print(f"To: {msg['To']}")
            if msg["Cc"]:
                print(f"Cc: {msg['Cc']}")
            print(f"Subject: {msg['Subject']}")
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
