"""Thin Python shell over the Rust `social::telegram` (`grammers-client`) core."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any, Mapping, Sequence

from curation_utils import _core
from curation_utils.social._oauth import read_text_with_attribution

default_session_file = _core.tg_default_session_file
sanitize_filename = _core.tg_sanitize_filename
_format_size = _core.tg_format_size


def resolve_credentials(
    api_id: int | str | None = None,
    api_hash: str | None = None,
    phone: str | None = None,
    session_file: str | None = None,
    session_string: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.tg_resolve_credentials(
        api_id=str(api_id) if api_id is not None else None,
        api_hash=api_hash,
        phone=phone,
        session_file=session_file,
        session_string=session_string,
        tokens_toml=tokens_toml,
    )


def load_sync_state(state_file: str | Path) -> dict[str, Any]:
    return _core.tg_load_sync_state(str(state_file))


def save_sync_state(state_file: str | Path, state: Mapping[str, Any]) -> Path:
    return Path(_core.tg_save_sync_state(str(state_file), dict(state)))


def update_sync_state_from_records(
    state_file: str | Path,
    chat_keys: Sequence[str],
    records: Sequence[Mapping[str, Any]],
    *,
    title: str = "",
) -> dict[str, Any]:
    return _core.tg_update_sync_state_from_records(
        str(state_file),
        list(chat_keys),
        [dict(r) for r in records],
        title=title,
    )


def is_pdf_document(doc_info: Mapping[str, Any] | None) -> bool:
    return _core.tg_is_pdf_document(dict(doc_info) if doc_info is not None else None)


def matches_extension_filter(
    doc_info: Mapping[str, Any] | None,
    *,
    pdfs_only: bool = False,
    extensions: Sequence[str] = (),
) -> bool:
    return _core.tg_matches_extension_filter(
        dict(doc_info) if doc_info is not None else None,
        pdfs_only=pdfs_only,
        extensions=list(extensions),
    )


def plan_download_path(
    out_dir: str | Path,
    filename: str,
    msg_id: int,
    expected_size: int = 0,
) -> tuple[Path, bool]:
    path_str, skip = _core.tg_plan_download_path(
        str(out_dir), filename, int(msg_id), expected_size=int(expected_size)
    )
    return Path(path_str), skip


def select_dialog_match(dialogs: Sequence[Mapping[str, Any]], query: str) -> Mapping[str, Any]:
    return _core.tg_select_dialog_match([dict(d) for d in dialogs], query)


def _build_client(creds: Mapping[str, Any]):
    return _RustTelegramCompatClient(creds)


class _RustTelegramCompatClient:
    """Thin async compatibility adapter delegating to Rust `_core` (`grammers-client`)."""

    def __init__(self, creds: Mapping[str, Any]):
        self._creds = dict(creds)
        self._connected = False

    def is_connected(self) -> bool:
        return self._connected

    async def connect(self) -> None:
        self._connected = True

    async def disconnect(self) -> None:
        self._connected = False

    async def is_user_authorized(self) -> bool:
        _core.tg_whoami(self._creds)
        return True

    async def get_entity(self, chat: str):
        return chat

    async def get_messages(self, entity: Any, ids: Any = None):
        chat = str(entity)
        if isinstance(ids, int):
            rows = _core.tg_fetch_messages(self._creds, chat, min_id=ids - 1, max_id=ids + 1, limit=5)
            return next((_MsgShim(r, chat) for r in rows if int(r["id"]) == ids), None)
        if isinstance(ids, (list, tuple)):
            id_set = [int(i) for i in ids]
            if not id_set:
                return []
            rows = _core.tg_fetch_messages(
                self._creds,
                chat,
                min_id=min(id_set) - 1,
                max_id=max(id_set) + 1,
                limit=len(id_set) * 2 + 10,
            )
            by_id = {int(r["id"]): _MsgShim(r, chat) for r in rows}
            return [by_id.get(i) for i in id_set]
        return []

    async def download_media(self, msg: Any, file: str, progress_callback=None):
        p = Path(file)
        res = _core.tg_download_documents(
            self._creds,
            msg._chat,
            str(p.parent),
            min_id=int(msg.id) - 1,
            max_id=int(msg.id) + 1,
            limit=1,
            write_manifest=False,
        )
        items = res.get("items") or []
        if items and items[0].get("local_path") and Path(items[0]["local_path"]).exists():
            Path(items[0]["local_path"]).replace(p)
            return str(p)
        return None


class _MsgShim:
    def __init__(self, row: Mapping[str, Any], chat: str):
        self.id = int(row["id"])
        self._chat = chat
        doc = row.get("document")
        self.document = (
            type("_Doc", (), {
                "mime_type": doc.get("mime_type", ""),
                "size": doc.get("size_bytes", 0),
                "attributes": [type("_Attr", (), {"file_name": doc.get("filename", "")})()],
            })()
            if isinstance(doc, Mapping)
            else None
        )
        self.file = (
            type("_File", (), {
                "name": doc.get("filename", ""),
                "mime_type": doc.get("mime_type", ""),
                "size": doc.get("size_bytes", 0),
                "ext": doc.get("ext", ""),
            })()
            if isinstance(doc, Mapping)
            else None
        )


async def _resolve_entity(client: Any, chat: str) -> Any:
    raw = str(chat or "").strip()
    if hasattr(client, "get_entity"):
        return await client.get_entity(int(raw) if raw.lstrip("-").isdigit() else raw)
    return raw


def extract_document_info(msg: Any) -> dict[str, Any] | None:
    doc = getattr(msg, "document", None)
    file_obj = getattr(msg, "file", None)
    if doc is None and file_obj is None:
        return None
    filename = getattr(file_obj, "name", None) or ""
    if not filename and doc is not None:
        for attr in getattr(doc, "attributes", None) or ():
            attr_name = getattr(attr, "file_name", None)
            if attr_name:
                filename = str(attr_name)
                break
    mime_type = str(getattr(doc, "mime_type", None) or getattr(file_obj, "mime_type", None) or "").strip().lower()
    size_bytes = int(getattr(doc, "size", None) or getattr(file_obj, "size", None) or 0)
    ext = str(getattr(file_obj, "ext", None) or "").strip()
    if not ext and filename and "." in filename:
        ext = "." + filename.rsplit(".", 1)[-1]
    msg_id = getattr(msg, "id", "unknown")
    if not filename:
        suffix = ext if ext.startswith(".") else (f".{ext}" if ext else "")
        filename = f"msg_{msg_id}{suffix}"
    return {
        "filename": sanitize_filename(filename, f"msg_{msg_id}"),
        "mime_type": mime_type,
        "size_bytes": size_bytes,
        "ext": ext.lower(),
    }


async def _download_media_with_watchdog(
    client: Any,
    msg: Any,
    part_path: Path,
    *,
    stall_timeout: float = 120.0,
    file_timeout: float | None = None,
    poll_interval: float = 10.0,
) -> Any:
    import asyncio
    timeout = min(t for t in (stall_timeout, file_timeout) if t is not None) if (stall_timeout or file_timeout) else None
    coro = client.download_media(msg, file=str(part_path))
    if timeout is not None:
        return await asyncio.wait_for(coro, timeout=timeout)
    return await coro


def list_dialogs(
    *,
    query: str | None = None,
    channels_only: bool = False,
    limit: int = 100,
    api_id: int | str | None = None,
    api_hash: str | None = None,
    session_file: str | None = None,
    tokens_toml: str | None = None,
) -> list[dict[str, Any]]:
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return _core.tg_list_dialogs(creds, query=query, channels_only=channels_only, limit=limit)


def audit_user_dms(
    *,
    min_msgs: int = 4,
    sample_limit: int = 20,
    max_dialogs: int = 0,
    only_named: bool = True,
    api_id: int | str | None = None,
    api_hash: str | None = None,
    session_file: str | None = None,
    tokens_toml: str | None = None,
) -> list[dict[str, Any]]:
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return _core.tg_audit_user_dms(
        creds,
        min_msgs=min_msgs,
        sample_limit=sample_limit,
        max_dialogs=max_dialogs,
        only_named=only_named,
    )


def fetch_messages(
    chat: str,
    *,
    search: str | None = None,
    limit: int = 50,
    min_id: int = 0,
    max_id: int = 0,
    after: str | None = None,
    before: str | None = None,
    pdfs_only: bool = False,
    media_only: bool = False,
    extensions: Sequence[str] = (),
    state_file: str | Path | None = None,
    api_id: int | str | None = None,
    api_hash: str | None = None,
    session_file: str | None = None,
    tokens_toml: str | None = None,
) -> list[dict[str, Any]]:
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return _core.tg_fetch_messages(
        creds,
        chat,
        search=search,
        limit=limit,
        min_id=min_id,
        max_id=max_id,
        after=after,
        before=before,
        pdfs_only=pdfs_only,
        media_only=media_only,
        extensions=list(extensions),
        state_file=str(state_file) if state_file is not None else None,
    )


def download_documents(
    chat: str,
    out_dir: str | Path,
    *,
    search: str | None = None,
    limit: int = 0,
    min_id: int = 0,
    max_id: int = 0,
    after: str | None = None,
    before: str | None = None,
    pdfs_only: bool = False,
    extensions: Sequence[str] = (),
    write_manifest: bool = True,
    dry_run: bool = False,
    state_file: str | Path | None = None,
    retries: int = 3,
    stall_timeout: float = 120.0,
    file_timeout: float | None = None,
    api_id: int | str | None = None,
    api_hash: str | None = None,
    session_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return _core.tg_download_documents(
        creds,
        chat,
        str(out_dir),
        search=search,
        limit=limit,
        min_id=min_id,
        max_id=max_id,
        after=after,
        before=before,
        pdfs_only=pdfs_only,
        extensions=list(extensions),
        write_manifest=write_manifest,
        dry_run=dry_run,
        state_file=str(state_file) if state_file is not None else None,
        retries=retries,
        stall_timeout=stall_timeout,
        file_timeout=file_timeout,
    )


def send_message(
    chat: str,
    text: str,
    *,
    reply_to: int | None = None,
    api_id: int | str | None = None,
    api_hash: str | None = None,
    session_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return _core.tg_send_message(creds, chat, text, reply_to=reply_to)


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Telegram MTProto CLI backed by Rust grammers-client")
    parser.add_argument("--tokens-toml", default=None)
    parser.add_argument("--session-file", default=None)
    parser.add_argument("--api-id", default=None)
    parser.add_argument("--api-hash", default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth")
    auth_p.add_argument("--phone", default=None)
    auth_p.add_argument("--qr", action="store_true")
    auth_p.add_argument("--timeout", type=int, default=120)

    sub.add_parser("whoami")

    dlg_p = sub.add_parser("dialogs")
    dlg_p.add_argument("--query", default=None)
    dlg_p.add_argument("--channels-only", action="store_true")
    dlg_p.add_argument("--limit", type=int, default=100)
    dlg_p.add_argument("--json", action="store_true")

    adms_p = sub.add_parser("audit-dms")
    adms_p.add_argument("--min-msgs", type=int, default=4)
    adms_p.add_argument("--sample-limit", type=int, default=20)
    adms_p.add_argument("--max-dialogs", type=int, default=0)
    adms_p.add_argument("--include-unnamed", action="store_true")
    adms_p.add_argument("--json", action="store_true")

    msg_p = sub.add_parser("messages")
    msg_p.add_argument("--chat", required=True)
    msg_p.add_argument("--search", default=None)
    msg_p.add_argument("--limit", type=int, default=30)
    msg_p.add_argument("--pdfs-only", action="store_true")
    msg_p.add_argument("--media-only", action="store_true")
    msg_p.add_argument("--ext", default="")
    msg_p.add_argument("--min-id", type=int, default=0)
    msg_p.add_argument("--max-id", type=int, default=0)
    msg_p.add_argument("--after", default=None)
    msg_p.add_argument("--before", default=None)
    msg_p.add_argument("--state-file", default=None)
    msg_p.add_argument("--json", action="store_true")

    dl_p = sub.add_parser("download")
    dl_p.add_argument("--chat", required=True)
    dl_p.add_argument("--out-dir", required=True)
    dl_p.add_argument("--pdfs-only", action="store_true")
    dl_p.add_argument("--ext", default="")
    dl_p.add_argument("--search", default=None)
    dl_p.add_argument("--limit", type=int, default=0)
    dl_p.add_argument("--min-id", type=int, default=0)
    dl_p.add_argument("--max-id", type=int, default=0)
    dl_p.add_argument("--after", default=None)
    dl_p.add_argument("--before", default=None)
    dl_p.add_argument("--state-file", default=None)
    dl_p.add_argument("--no-manifest", action="store_true")
    dl_p.add_argument("--dry-run", action="store_true")
    dl_p.add_argument("--retries", type=int, default=3)
    dl_p.add_argument("--stall-timeout", type=float, default=120.0)
    dl_p.add_argument("--file-timeout", type=float, default=None)

    send_p = sub.add_parser("send")
    send_p.add_argument("--chat", required=True)
    send_p.add_argument("--body-file", required=True)
    send_p.add_argument("--reply-to", type=int, default=None)
    send_p.add_argument("--llm-name", default=None)
    send_p.add_argument("--prompt", default=None)
    send_p.add_argument("--dry-run", action="store_true")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "send":
        text = read_text_with_attribution(args.body_file, args.llm_name, args.prompt)
        if not text.strip():
            raise ValueError("Telegram message text must be non-empty.")
        if args.dry_run:
            print("=== DRY RUN (not sent) ===")
            print(f"chat: {args.chat}")
            if args.reply_to is not None:
                print(f"reply_to: {args.reply_to}")
            print("---\n" + text)
            return 0
        res = send_message(
            args.chat,
            text,
            reply_to=args.reply_to,
            api_id=args.api_id,
            api_hash=args.api_hash,
            session_file=args.session_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Sent Telegram message id={res['id']} to {res['chat']}")
        return 0

    creds = resolve_credentials(
        api_id=args.api_id,
        api_hash=args.api_hash,
        phone=getattr(args, "phone", None),
        session_file=args.session_file,
        tokens_toml=args.tokens_toml,
    )

    if args.command == "auth":
        me = _core.tg_auth(creds, use_qr=args.qr, timeout_seconds=args.timeout)
        print(f"Authenticated Telegram user: {me['first_name']} {me['last_name']} (@{me['username'] or '-'}, id={me['id']})")
        return 0

    if args.command == "whoami":
        me = _core.tg_whoami(creds)
        print(f"Telegram account: {me['first_name']} {me['last_name']} (@{me['username'] or '-'}, id={me['id']})")
        return 0

    if args.command == "dialogs":
        rows = _core.tg_list_dialogs(creds, query=args.query, channels_only=args.channels_only, limit=args.limit)
        if args.json:
            print(json.dumps(rows, ensure_ascii=False, indent=2))
            return 0
        for r in rows:
            uname = f"@{r['username']}" if r["username"] else "-"
            print(f"{r['id']}\t{r['kind']}\t{uname}\tunread={r['unread_count']}\t{r['title']}")
        return 0

    if args.command == "audit-dms":
        rows = _core.tg_audit_user_dms(
            creds,
            min_msgs=args.min_msgs,
            sample_limit=args.sample_limit,
            max_dialogs=args.max_dialogs,
            only_named=not args.include_unnamed,
        )
        if args.json:
            print(json.dumps(rows, ensure_ascii=False, indent=2))
            return 0
        for r in rows:
            uname = f"@{r['username']}" if r["username"] else "-"
            ph = r["phone"] or "-"
            print(f"{r['total_msgs']:4d}\t{r['last_message_date'][:10]}\t{r['id']}\t{uname}\t{ph}\t{r['title']}")
        return 0

    if args.command == "messages":
        exts = [e for e in args.ext.split(",") if e.strip()]
        rows = _core.tg_fetch_messages(
            creds,
            args.chat,
            search=args.search,
            limit=args.limit,
            min_id=args.min_id,
            max_id=args.max_id,
            after=args.after,
            before=args.before,
            pdfs_only=args.pdfs_only,
            media_only=args.media_only,
            extensions=exts,
            state_file=args.state_file,
        )
        if args.json:
            print(json.dumps(rows, ensure_ascii=False, indent=2))
            return 0
        for m in rows:
            doc = m.get("document")
            doc_str = f" [{doc['filename']} ({_format_size(doc['size_bytes'])})]" if doc else ""
            snippet = " ".join((m.get("text") or "").split())
            print(f"[{m['id']}] {m['date'][:16]}{doc_str} {snippet}".rstrip())
        return 0

    if args.command == "download":
        exts = [e for e in args.ext.split(",") if e.strip()]
        res = _core.tg_download_documents(
            creds,
            args.chat,
            args.out_dir,
            search=args.search,
            limit=args.limit,
            min_id=args.min_id,
            max_id=args.max_id,
            after=args.after,
            before=args.before,
            pdfs_only=args.pdfs_only,
            extensions=exts,
            write_manifest=not args.no_manifest,
            dry_run=args.dry_run,
            state_file=args.state_file,
            retries=args.retries,
            stall_timeout=args.stall_timeout,
            file_timeout=args.file_timeout,
        )
        prefix = "DRY RUN — " if args.dry_run else ""
        print(
            f"{prefix}chat={res['chat']} matched={res['matched']} "
            f"downloaded={res['downloaded']} skipped={res['skipped']} out_dir={res['out_dir']}"
        )
        for item in res["items"]:
            doc = item["document"]
            print(f"  [{item['id']}] {item['status']}: {doc['filename']} ({_format_size(doc['size_bytes'])})")
        if res.get("manifest_path"):
            print(f"Manifest: {res['manifest_path']}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
