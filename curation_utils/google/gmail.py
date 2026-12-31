"""Thin Python shell over the Rust `google::gmail` core (`curation_utils._core`)."""

from __future__ import annotations

import argparse
import base64
from email import policy
from email.parser import BytesParser
import json
import os
from pathlib import Path
import sys
import time
from typing import Any, Callable, Iterable, Mapping, Sequence, TypeVar

from curation_utils import _core

DEFAULT_GOOGLE_KEY = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/ocr_app_oauth.json"
)
DEFAULT_SCOPES = (
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://www.googleapis.com/auth/gmail.send",
    "https://www.googleapis.com/auth/gmail.modify",
)
DEFAULT_GMAIL_FONT_SIZE = "large"

default_google_key = _core.gmail_default_google_key
normalize_reply_subject = _core.gmail_normalize_reply_subject
merge_references = _core.gmail_merge_references
format_agent_attribution = _core.gmail_format_agent_attribution
prepend_agent_attribution = _core.gmail_prepend_agent_attribution


def default_token_file(google_key: str | os.PathLike[str] | None = None) -> str:
    return _core.gmail_default_token_file(str(google_key) if google_key is not None else None)


def extract_header(headers: Iterable[Mapping[str, str]], name: str) -> str:
    pairs = [(str(h.get("name", "")), str(h.get("value", ""))) for h in (headers or ())]
    return _core.gmail_extract_header(pairs, name)


def prepend_review_header(
    body: str,
    *,
    confidence: str = "",
    open_question: str = "",
    bold: bool = True,
) -> str:
    return _core.gmail_prepend_review_header(body, confidence=confidence, open_question=open_question, bold=bold)


def markdown_to_gmail_html(md_text: str, *, font_size: str = DEFAULT_GMAIL_FONT_SIZE) -> str:
    return _core.gmail_markdown_to_html(md_text or "", font_size=font_size)


def is_rate_limit_error(exc: BaseException) -> bool:
    return _core.gmail_is_rate_limit_error(str(exc))


_T = TypeVar("_T")


def call_with_backoff(
    fn: Callable[[], _T],
    *,
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> _T:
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
    return _core.gmail_extract_group_addresses(
        [dict(m) for m in messages],
        domain=domain,
        exclude_substrings=list(exclude_substrings),
    )


def pick_reply_parent(
    messages: Sequence[Mapping[str, str]],
    *,
    preferred_recipient: str | None = None,
) -> tuple[dict[str, str], bool]:
    return _core.gmail_pick_reply_parent(
        [dict(m) for m in messages],
        preferred_recipient=preferred_recipient,
    )


class _RustGmailService:
    """Adapter presenting a minimal `.users()...execute()` surface backed by Rust `GmailServiceCore`."""

    def __init__(self, core: _core.GmailServiceCore):
        self._core = core

    def users(self):
        return self

    def getProfile(self, userId: str = "me"):  # noqa: N802
        core = self._core
        return type("_Call", (), {"execute": lambda _s: core.get_profile(user_id=userId)})()

    def messages(self):
        return self

    def get(self, userId: str = "me", id: str = "", format: str = "minimal", messageId: str = ""):
        core = self._core
        if getattr(self, "_is_attachments", False):
            return type("_Call", (), {"execute": lambda _s: {"data": base64.urlsafe_b64encode(core.get_attachment(messageId, id, user_id=userId)).decode("ascii")}})()
        return type("_Call", (), {"execute": lambda _s: core.get_message(id, format=format, user_id=userId)})()

    def attachments(self):
        att = _RustGmailService(self._core)
        att._is_attachments = True
        return att

    def send(self, userId: str = "me", body: Mapping[str, Any] | None = None):
        core = self._core
        raw = str((body or {}).get("raw", ""))
        tid = (body or {}).get("threadId")
        lids = (body or {}).get("labelIds")
        label_ids = [str(x) for x in lids] if isinstance(lids, (list, tuple)) else None
        return type("_Call", (), {"execute": lambda _s: core.send_raw(raw, thread_id=tid, user_id=userId, label_ids=label_ids)})()

    def modify(self, userId: str = "me", id: str = "", body: Mapping[str, Any] | None = None):
        core = self._core
        add_ids = [str(x) for x in ((body or {}).get("addLabelIds") or ())]
        rem_ids = [str(x) for x in ((body or {}).get("removeLabelIds") or ())]
        return type("_Call", (), {"execute": lambda _s: core.modify_message(id, add_label_ids=add_ids, remove_label_ids=rem_ids, user_id=userId)})()

    def batchModify(self, userId: str = "me", body: Mapping[str, Any] | None = None):  # noqa: N802
        core = self._core
        msg_ids = [str(x) for x in ((body or {}).get("ids") or ())]
        add_ids = [str(x) for x in ((body or {}).get("addLabelIds") or ())]
        rem_ids = [str(x) for x in ((body or {}).get("removeLabelIds") or ())]
        return type("_Call", (), {"execute": lambda _s: {"modified": core.batch_modify_messages(msg_ids, add_label_ids=add_ids, remove_label_ids=rem_ids, user_id=userId)}})()


def build_service(
    google_key: str | os.PathLike[str] | None = None,
    token_file: str | os.PathLike[str] | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    interactive: bool = True,
):
    core = _core.GmailServiceCore(
        google_key=str(google_key) if google_key is not None else None,
        token_file=str(token_file) if token_file is not None else None,
        scopes=list(scopes),
        interactive=interactive,
    )
    return _RustGmailService(core)


def list_messages(service, query: str, max_results: int = 5, user_id: str = "me") -> list[dict[str, str]]:
    if isinstance(service, _RustGmailService):
        return service._core.list_messages(query, max_results=max_results, user_id=user_id)
    resp = service.users().messages().list(userId=user_id, q=query, maxResults=max_results).execute()
    return list(resp.get("messages") or [])


def find_latest_message(service, query: str, user_id: str = "me") -> dict[str, str] | None:
    matches = list_messages(service, query=query, max_results=1, user_id=user_id)
    return matches[0] if matches else None


def get_attachment(service, msg_id: str, attachment_id: str, user_id: str = "me") -> bytes:
    if isinstance(service, _RustGmailService):
        return service._core.get_attachment(msg_id, attachment_id, user_id=user_id)
    resp = service.users().messages().attachments().get(userId=user_id, messageId=msg_id, id=attachment_id).execute()
    return base64.urlsafe_b64decode(resp.get("data", ""))


def modify_message_labels(
    service,
    msg_id: str,
    *,
    add_label_ids: Sequence[str] = (),
    remove_label_ids: Sequence[str] = (),
    user_id: str = "me",
) -> dict[str, Any]:
    if isinstance(service, _RustGmailService):
        return service._core.modify_message(
            msg_id,
            add_label_ids=list(add_label_ids),
            remove_label_ids=list(remove_label_ids),
            user_id=user_id,
        )
    body = {
        "addLabelIds": list(add_label_ids),
        "removeLabelIds": list(remove_label_ids),
    }
    return service.users().messages().modify(userId=user_id, id=msg_id, body=body).execute()


def mark_as_read(service, message_ids: Sequence[str], user_id: str = "me") -> int:
    clean_ids = [str(mid).strip() for mid in message_ids if str(mid).strip()]
    if not clean_ids:
        return 0
    if isinstance(service, _RustGmailService):
        return service._core.batch_modify_messages(
            clean_ids,
            add_label_ids=[],
            remove_label_ids=["UNREAD"],
            user_id=user_id,
        )
    modified = 0
    for start in range(0, len(clean_ids), 1000):
        chunk = clean_ids[start : start + 1000]
        service.users().messages().batchModify(
            userId=user_id,
            body={"ids": chunk, "removeLabelIds": ["UNREAD"]},
        ).execute()
        modified += len(chunk)
    return modified


def clear_fixed_ci_emails(
    service,
    *,
    limit: int = 50,
    dry_run: bool = False,
    user_id: str = "me",
) -> dict[str, Any]:
    if isinstance(service, _RustGmailService):
        return service._core.clear_fixed_ci_emails(limit=limit, dry_run=dry_run, user_id=user_id)
    raise TypeError("clear_fixed_ci_emails requires _RustGmailService")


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
    if isinstance(service, _RustGmailService):
        return call_with_backoff(
            lambda: service._core.list_threads(query, max_results=max_results, user_id=user_id),
            max_retries=max_retries,
            base_backoff_seconds=base_backoff_seconds,
            sleep_fn=sleep_fn,
        )
    return []


def get_thread_messages(
    service,
    thread_id: str,
    *,
    user_id: str = "me",
    include_body: bool = False,
    max_retries: int = 5,
    base_backoff_seconds: float = 20.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> list[dict[str, str]]:
    if isinstance(service, _RustGmailService):
        fn = (
            (lambda: service._core.get_thread_messages_full(thread_id, user_id=user_id))
            if include_body
            else (lambda: service._core.get_thread_messages(thread_id, user_id=user_id))
        )
        return call_with_backoff(
            fn,
            max_retries=max_retries,
            base_backoff_seconds=base_backoff_seconds,
            sleep_fn=sleep_fn,
        )
    return []


def _format_addresses(addresses: str | Sequence[str]) -> str:
    if isinstance(addresses, str):
        return addresses.strip()
    return ", ".join(addr.strip() for addr in addresses if addr and addr.strip())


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
):
    built = _core.gmail_build_message_payload(
        to=_format_addresses(to),
        subject=subject,
        body=body,
        cc=_format_addresses(cc) if cc else None,
        bcc=_format_addresses(bcc) if bcc else None,
        reply_to={str(k): str(v) for k, v in reply_to.items()} if reply_to else None,
        html_body=html_body,
        markdown_html=markdown_html,
        font_size=font_size,
    )
    raw_bytes = base64.urlsafe_b64decode(built["raw"].encode("ascii"))
    msg = BytesParser(policy=policy.default).parsebytes(raw_bytes)
    payload: dict[str, str] = {"raw": built["raw"]}
    if built.get("thread_id"):
        payload["threadId"] = built["thread_id"]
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
    return _core.gmail_resolve_manifest_recipients(
        dict(draft),
        recipient_mode=recipient_mode,
        self_email=self_email,
        excluded_groups=list(excluded_groups),
    )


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


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Gmail API CLI backed by curation_utils._core")
    parser.add_argument("--google-key", default=None, help="Path to OAuth client-secrets JSON")
    parser.add_argument("--token-file", default=None, help="Path to OAuth token JSON cache")
    parser.add_argument("--no-interactive", action="store_true", help="Fail instead of opening browser OAuth")

    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("auth", help="Authorize/refresh credentials and verify Gmail profile")

    latest_p = sub.add_parser("latest", help="Show latest messages matching a Gmail search query")
    latest_p.add_argument("--q", required=True, help="Gmail search query")
    latest_p.add_argument("--limit", type=int, default=5, help="Maximum messages to display")

    mark_read_p = sub.add_parser("mark-read", help="Mark matching or specified messages as read (remove UNREAD)")
    mark_read_p.add_argument("--q", default=None, help="Gmail search query for messages to mark as read")
    mark_read_p.add_argument("--id", action="append", dest="ids", default=[], help="Explicit Gmail message ID (repeatable)")
    mark_read_p.add_argument("--limit", type=int, default=50, help="Maximum messages to fetch for --q")
    mark_read_p.add_argument("--dry-run", action="store_true", help="List matching messages without modifying labels")

    clear_ci_p = sub.add_parser("clear-fixed-ci", help="Mark unread GitHub Actions breakage emails as read if the latest run succeeded")
    clear_ci_p.add_argument("--limit", type=int, default=50, help="Maximum unread failure emails to inspect")
    clear_ci_p.add_argument("--dry-run", action="store_true", help="Check workflow status without modifying Gmail labels")

    send_p = sub.add_parser("send", help="Send a new email or reply under the latest matching thread")
    send_p.add_argument("--to", required=True, help="Recipient email address(es)")
    send_p.add_argument("--subject", default=None, help="Email subject (optional with --reply-query)")
    send_p.add_argument("--reply-query", default=None, help="Gmail query for parent thread to reply under")
    send_p.add_argument("--cc", default=None, help="CC address(es)")
    send_p.add_argument("--bcc", default=None, help="BCC address(es)")
    send_p.add_argument("--body-file", required=True, help="UTF-8 text file for body, or '-' for stdin")
    send_p.add_argument("--llm-name", default=None, help="Prepend agent attribution with LLM name")
    send_p.add_argument("--prompt", default=None, help="User prompt summary for agent attribution")
    send_p.add_argument("--font-size", default=DEFAULT_GMAIL_FONT_SIZE, help="CSS font-size for rendered HTML email")
    send_p.add_argument("--plain-only", action="store_true", help="Send plain text only")
    send_p.add_argument("--mark-unread", action="store_true", help="Request labelIds=['UNREAD'] on send and verify")
    send_p.add_argument("--dry-run", action="store_true", help="Preview message headers without sending")

    manifest_p = sub.add_parser("send-manifest", help="Dry-run validate or live-send a JSON reply manifest")
    manifest_p.add_argument("manifest", help="Path to send_manifest.json")
    manifest_p.add_argument("--execute", action="store_true", help="Actually send emails")
    manifest_p.add_argument("--recipient-mode", choices=("list-only", "preserve-groups", "self-only"), default="list-only")
    manifest_p.add_argument("--self-email", default=None)
    manifest_p.add_argument("--only", default="")
    manifest_p.add_argument("--skip", default="")
    manifest_p.add_argument("--include-duplicates", action="store_true")
    manifest_p.add_argument("--delay", type=float, default=6.0)
    manifest_p.add_argument("--sent-log", default=None)
    manifest_p.add_argument("--font-size", default=DEFAULT_GMAIL_FONT_SIZE)
    manifest_p.add_argument("--plain-only", action="store_true")
    manifest_p.add_argument("--exclude-group", action="append", default=None)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "send-manifest":
        service = (
            build_service(google_key=args.google_key, token_file=args.token_file, interactive=not args.no_interactive)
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
        if isinstance(service, _RustGmailService):
            service._core.ensure_scopes(list(DEFAULT_SCOPES))
        profile = service.users().getProfile(userId="me").execute()
        print(
            f"Authenticated Gmail account: {profile.get('emailAddress')} "
            f"(token: {args.token_file or default_token_file(args.google_key)}, scopes: {', '.join(DEFAULT_SCOPES)})"
        )
        return 0

    if args.command == "mark-read":
        if not args.q and not args.ids:
            parser.error("mark-read requires --q and/or --id")
        matched = list_messages(service, query=args.q, max_results=args.limit) if args.q else []
        seen_ids: set[str] = set()
        target_ids: list[str] = []
        for item in matched:
            mid = str(item.get("id") or "").strip()
            if mid and mid not in seen_ids:
                seen_ids.add(mid)
                target_ids.append(mid)
        for mid in args.ids:
            mid_s = str(mid).strip()
            if mid_s and mid_s not in seen_ids:
                seen_ids.add(mid_s)
                target_ids.append(mid_s)
        if not target_ids:
            print("No matching messages.")
            return 0
        if args.dry_run:
            print(f"=== DRY RUN (would mark {len(target_ids)} message(s) as read) ===")
            for item in matched:
                print(f"- id={item.get('id')} | Date={item.get('date', '')} | Subject={item.get('subject', '')}")
            for mid in args.ids:
                mid_s = str(mid).strip()
                if mid_s and all(str(m.get("id") or "").strip() != mid_s for m in matched):
                    print(f"- id={mid_s}")
            return 0
        count = mark_as_read(service, target_ids)
        print(f"Marked {count} message(s) as read.")
        return 0

    if args.command == "clear-fixed-ci":
        report = clear_fixed_ci_emails(service, limit=args.limit, dry_run=args.dry_run)
        print(json.dumps(report, ensure_ascii=False))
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
        to_addr = args.to
        if to_addr.strip().lower() == "self":
            profile = service.users().getProfile(userId="me").execute()
            to_addr = str(profile.get("emailAddress") or "").strip()
            if not to_addr:
                raise RuntimeError("Could not resolve profile emailAddress for --to self")
        body = sys.stdin.read() if args.body_file == "-" else Path(args.body_file).read_text(encoding="utf-8")
        if args.llm_name or args.prompt:
            body = prepend_agent_attribution(body, args.llm_name or "", args.prompt or "")
        parent = None
        if args.reply_query:
            parent = find_latest_message(service, query=args.reply_query)
            if not parent:
                raise RuntimeError(f"No matching parent message found for query: {args.reply_query}")
        msg, payload = build_message_payload(
            to=to_addr,
            subject=args.subject,
            body=body,
            cc=args.cc,
            bcc=args.bcc,
            reply_to=parent,
            markdown_html=not args.plain_only,
            font_size=args.font_size,
        )
        if args.mark_unread:
            payload["labelIds"] = ["UNREAD"]
        if args.dry_run:
            print("=== DRY RUN (not sent) ===")
            print(f"To: {msg['To']}")
            if msg["Cc"]:
                print(f"Cc: {msg['Cc']}")
            print(f"Subject: {msg['Subject']}")
            print(f"Format: {'plain-only' if args.plain_only else f'HTML (font-size: {args.font_size}) + plain fallback'}")
            print(f"threadId: {payload.get('threadId', '<new thread>')}")
            if args.mark_unread:
                print(f"labelIds: {payload.get('labelIds')}")
            print(f"In-Reply-To: {msg.get('In-Reply-To', '')}")
            print(f"References: {msg.get('References', '')}")
            print("---")
            print(body)
            return 0

        try:
            sent = service.users().messages().send(userId="me", body=payload).execute()
        except Exception as exc:
            if args.mark_unread:
                print(f"Warning: messages.send with labelIds=['UNREAD'] rejected ({exc}); falling back to plain send.")
                payload.pop("labelIds", None)
                sent = service.users().messages().send(userId="me", body=payload).execute()
            else:
                raise
        msg_id = sent.get("id")
        unread_note = ""
        if args.mark_unread and msg_id:
            try:
                detail = service.users().messages().get(userId="me", id=msg_id, format="minimal").execute()
                labels = detail.get("labelIds") or []
                unread_note = f" UNREAD={'UNREAD' in labels} (labels={labels})"
            except Exception as exc:
                unread_note = f" UNREAD verification failed: {exc}"
        print(f"Sent message id={msg_id} threadId={sent.get('threadId')}{unread_note}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
