"""Telegram MTProto user client helper (via Telethon) for reading chats/channels and downloading PDFs."""

from __future__ import annotations

import argparse
import asyncio
import contextlib
import datetime as dt
import getpass
import json
import os
from pathlib import Path
import re
import time
from typing import Any, Mapping, Sequence

from curation_utils.social._oauth import (
    default_social_token_file,
    load_toml_section,
    read_text_with_attribution,
)


def default_session_file() -> str:
    """Resolve the persistent Telethon SQLite session path under `kunchikA/social/`."""
    return default_social_token_file("telegram.session")


def _import_telethon() -> tuple[Any, Any, Any, Any]:
    """Lazily import Telethon so bare `curation_utils` installs work without extras."""
    try:
        from telethon import TelegramClient, errors, types
        from telethon.sessions import StringSession
    except ImportError as exc:
        raise RuntimeError(
            "Telethon is required for Telegram MTProto access. "
            "Install it in your venv with `pip install telethon`."
        ) from exc
    return TelegramClient, errors, types, StringSession


def _pick_section_credential(
    section: Mapping[str, Any],
    exact_keys: Sequence[str],
    suffix: str,
) -> str:
    for key in exact_keys:
        val = str(section.get(key) or "").strip()
        if val:
            return val
    matches = [
        str(val).strip()
        for key, val in section.items()
        if str(key).endswith(suffix) and str(val or "").strip()
    ]
    if len(matches) == 1:
        return matches[0]
    return ""


def resolve_credentials(
    api_id: int | str | None = None,
    api_hash: str | None = None,
    phone: str | None = None,
    session_file: str | None = None,
    session_string: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Resolve Telegram MTProto credentials from args, `tokens.toml` `[telegram]`, or env vars."""
    section = load_toml_section("telegram", tokens_toml=tokens_toml)
    raw_id = (
        api_id
        if api_id is not None
        else (
            _pick_section_credential(section, ("api_id", "bhaTa_api_id"), "_api_id")
            or os.environ.get("TELEGRAM_API_ID")
            or ""
        )
    )
    raw_hash = (
        api_hash
        or _pick_section_credential(section, ("api_hash", "bhaTa_api_hash"), "_api_hash")
        or os.environ.get("TELEGRAM_API_HASH")
        or ""
    ).strip()
    raw_phone = (phone or section.get("phone") or os.environ.get("TELEGRAM_PHONE") or "").strip()
    raw_session_str = (
        session_string
        or section.get("session_string")
        or os.environ.get("TELEGRAM_SESSION_STRING")
        or ""
    ).strip()
    resolved_session_file = os.path.expanduser(
        session_file or section.get("session_file") or default_session_file()
    )

    id_str = str(raw_id).strip()
    if not id_str or not raw_hash:
        bot_note = (
            " Note: `[telegram].botfather_http` is a Bot API token and cannot read personal chats or subscribed channels."
            if section.get("botfather_http")
            else ""
        )
        missing = ", ".join(
            name for name, val in (("api_id", id_str), ("api_hash", raw_hash)) if not val
        )
        raise RuntimeError(
            "Telegram MTProto access requires `api_id` and `api_hash` under `[telegram]` in tokens.toml "
            "(create one at https://my.telegram.org -> API development tools, or set TELEGRAM_API_ID / "
            f"TELEGRAM_API_HASH). Currently missing: {missing}.{bot_note}"
        )
    try:
        parsed_id = int(id_str)
    except ValueError as exc:
        raise ValueError(f"Telegram `api_id` must be an integer, got: {raw_id!r}") from exc

    return {
        "api_id": parsed_id,
        "api_hash": raw_hash,
        "phone": raw_phone,
        "session_file": resolved_session_file,
        "session_string": raw_session_str,
    }


def _chmod_0600(path: str | Path) -> None:
    try:
        p = Path(path)
        if p.exists():
            os.chmod(p, 0o600)
    except OSError:
        pass


def _build_client(creds: Mapping[str, Any]) -> Any:
    TelegramClient, _errors, _types, StringSession = _import_telethon()
    if creds.get("session_string"):
        session: Any = StringSession(creds["session_string"])
    else:
        session_path = Path(str(creds["session_file"]))
        session_path.parent.mkdir(parents=True, exist_ok=True)
        session = str(session_path)
    return TelegramClient(session, int(creds["api_id"]), str(creds["api_hash"]))


def _parse_date_bound(value: str | None, *, end_of_day: bool = False) -> dt.datetime | None:
    if not value:
        return None
    cleaned = value.strip()
    if not cleaned:
        return None
    try:
        if "T" in cleaned or " " in cleaned:
            parsed = dt.datetime.fromisoformat(cleaned)
        else:
            d = dt.date.fromisoformat(cleaned)
            t = dt.time(23, 59, 59, 999999) if end_of_day else dt.time(0, 0, 0)
            parsed = dt.datetime.combine(d, t)
    except ValueError as exc:
        raise ValueError(f"Expected ISO date/datetime (e.g. 2026-12-01), got: {value!r}") from exc
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=dt.timezone.utc)
    return parsed


def load_sync_state(state_file: str | Path) -> dict[str, Any]:
    """Load JSON sync checkpoint mapping chat IDs to `last_message_id` / `last_message_date`."""
    path = Path(os.path.expanduser(str(state_file)))
    if not path.exists():
        return {"chats": {}}
    raw = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(raw, dict):
        return {"chats": {}}
    chats = raw.get("chats")
    if not isinstance(chats, dict):
        raw["chats"] = {}
    return raw


def save_sync_state(state_file: str | Path, state: Mapping[str, Any]) -> Path:
    """Atomically write Telegram sync checkpoint JSON."""
    path = Path(os.path.expanduser(str(state_file)))
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp, path)
    return path


def _resolve_chat_state_entry(
    state: Mapping[str, Any],
    chat_keys: Sequence[str],
) -> tuple[str, dict[str, Any]]:
    chats = state.get("chats") or {}
    for key in chat_keys:
        if key and key in chats and isinstance(chats[key], dict):
            return key, dict(chats[key])
    primary = next((k for k in chat_keys if k), "unknown")
    return primary, {}


def _entity_chat_keys(entity: Any, fallback_chat: str) -> list[str]:
    keys: list[str] = []
    try:
        from telethon import utils as tl_utils  # type: ignore[import-not-found]

        keys.append(str(tl_utils.get_peer_id(entity)))
    except Exception:
        pass
    eid = getattr(entity, "id", None)
    if eid is not None:
        keys.append(str(eid))
    if fallback_chat:
        keys.append(str(fallback_chat).strip())
    dedup: list[str] = []
    for k in keys:
        if k and k not in dedup:
            dedup.append(k)
    return dedup


def update_sync_state_from_records(
    state_file: str | Path,
    chat_keys: Sequence[str],
    records: Sequence[Mapping[str, Any]],
    *,
    title: str = "",
) -> dict[str, Any]:
    """Advance incremental sync checkpoint using processed message records."""
    state = load_sync_state(state_file)
    key, entry = _resolve_chat_state_entry(state, chat_keys)
    prev_id = int(entry.get("last_message_id") or 0)
    prev_date = str(entry.get("last_message_date") or "")

    failed_ids = sorted(
        {
            int(r["id"])
            for r in records
            if r.get("status") == "empty_or_failed" and r.get("id") is not None
        }
    )
    earliest_failed = min(failed_ids) if failed_ids else None

    best_id = prev_id
    best_date = prev_date
    for r in records:
        if r.get("id") is None:
            continue
        rid = int(r["id"])
        if earliest_failed is not None and rid >= earliest_failed:
            continue
        if r.get("status") == "empty_or_failed":
            continue
        if rid > best_id:
            best_id = rid
            best_date = str(r.get("date") or best_date)

    entry["last_message_id"] = best_id
    entry["last_message_date"] = best_date
    entry["updated_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
    if title:
        entry["title"] = title
    if failed_ids:
        entry["failed_ids"] = failed_ids
    else:
        entry.pop("failed_ids", None)

    state.setdefault("chats", {})[key] = entry
    save_sync_state(state_file, state)
    return entry


def sanitize_filename(name: str | None, fallback_stem: str) -> str:
    """Clean a Telegram attachment filename while preserving Unicode/Indic characters."""
    raw = (name or "").strip().replace("\x00", "")
    # Strip any path components from untrusted attachment names.
    base = raw.replace("\\", "/").rsplit("/", 1)[-1].strip()
    if not base or base in (".", ".."):
        return fallback_stem
    cleaned = re.sub(r'[<>:"|?*\x00-\x1f]+', "_", base).strip()
    return cleaned or fallback_stem


def extract_document_info(msg: Any) -> dict[str, Any] | None:
    """Extract attachment metadata (`filename`, `mime_type`, `size_bytes`, `ext`) from a message."""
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

    mime_type = str(
        getattr(doc, "mime_type", None) or getattr(file_obj, "mime_type", None) or ""
    ).strip().lower()
    size_bytes = int(getattr(doc, "size", None) or getattr(file_obj, "size", None) or 0)
    ext = str(getattr(file_obj, "ext", None) or "").strip()
    if not ext and filename and "." in filename:
        ext = "." + filename.rsplit(".", 1)[-1]

    if not filename:
        msg_id = getattr(msg, "id", "unknown")
        suffix = ext if ext.startswith(".") else (f".{ext}" if ext else "")
        filename = f"msg_{msg_id}{suffix}"

    return {
        "filename": sanitize_filename(filename, f"msg_{getattr(msg, 'id', 'unknown')}"),
        "mime_type": mime_type,
        "size_bytes": size_bytes,
        "ext": ext.lower(),
    }


def is_pdf_document(doc_info: Mapping[str, Any] | None) -> bool:
    """Return True when extracted document metadata represents a PDF."""
    if not doc_info:
        return False
    mime = str(doc_info.get("mime_type") or "").lower()
    fname = str(doc_info.get("filename") or "").lower()
    ext = str(doc_info.get("ext") or "").lower()
    return mime == "application/pdf" or fname.endswith(".pdf") or ext == ".pdf"


def matches_extension_filter(
    doc_info: Mapping[str, Any] | None,
    *,
    pdfs_only: bool = False,
    extensions: Sequence[str] = (),
) -> bool:
    """Check whether a message's document matches `--pdfs-only` or `--ext` filters."""
    if not doc_info:
        return False
    if pdfs_only:
        return is_pdf_document(doc_info)
    norm_exts = tuple(
        (e.strip().lower() if e.strip().startswith(".") else "." + e.strip().lower())
        for e in extensions
        if e and e.strip()
    )
    if not norm_exts:
        return True
    fname = str(doc_info.get("filename") or "").lower()
    ext = str(doc_info.get("ext") or "").lower()
    return ext in norm_exts or any(fname.endswith(e) for e in norm_exts)


def plan_download_path(
    out_dir: str | Path,
    filename: str,
    msg_id: int,
    expected_size: int = 0,
) -> tuple[Path, bool]:
    """Choose a collision-safe target path and report whether an identical file already exists."""
    dest_dir = Path(out_dir)
    safe_name = sanitize_filename(filename, f"msg_{msg_id}")
    candidate = dest_dir / safe_name
    if candidate.exists():
        if expected_size > 0 and candidate.stat().st_size == expected_size:
            return candidate, True
        stem = candidate.stem
        suffix = candidate.suffix
        disambiguated = dest_dir / f"{stem}__{msg_id}{suffix}"
        if disambiguated.exists() and expected_size > 0 and disambiguated.stat().st_size == expected_size:
            return disambiguated, True
        return disambiguated, False
    return candidate, False


def select_dialog_match(dialogs: Sequence[Mapping[str, Any]], query: str) -> Mapping[str, Any]:
    """Select one dialog from cached dialog metadata by exact ID, `@username`, or title match."""
    q = (query or "").strip()
    if not q:
        raise ValueError("Chat query must be non-empty.")

    q_lower = q.lower()
    q_user = q_lower.lstrip("@")

    # 1. Exact numeric ID match
    try:
        target_id = int(q)
        for d in dialogs:
            if int(d["id"]) == target_id:
                return d
    except ValueError:
        pass

    # 2. Exact username match
    user_exact = [d for d in dialogs if (d.get("username") or "").lower() == q_user]
    if len(user_exact) == 1:
        return user_exact[0]

    # 3. Exact case-insensitive title match
    title_exact = [d for d in dialogs if (d.get("title") or "").strip().lower() == q_lower]
    if len(title_exact) == 1:
        return title_exact[0]

    # 4. Unique case-insensitive substring match across title or username
    sub_matches = [
        d
        for d in dialogs
        if q_lower in (d.get("title") or "").lower()
        or q_user in (d.get("username") or "").lower()
    ]
    if len(sub_matches) == 1:
        return sub_matches[0]
    if len(sub_matches) > 1:
        preview = "; ".join(
            f"{m.get('title')} (id={m.get('id')}, @{m.get('username') or '-'})"
            for m in sub_matches[:10]
        )
        raise RuntimeError(f"Ambiguous chat {query!r}; multiple dialogs matched: {preview}")

    raise RuntimeError(f"Could not find any Telegram dialog matching {query!r}.")


def _dialog_kind(dialog: Any) -> str:
    if getattr(dialog, "is_channel", False):
        entity = getattr(dialog, "entity", None)
        if getattr(entity, "megagroup", False):
            return "supergroup"
        return "channel"
    if getattr(dialog, "is_group", False):
        return "group"
    if getattr(dialog, "is_user", False):
        return "user"
    return "dialog"


def _serialize_dialog(dialog: Any) -> dict[str, Any]:
    entity = getattr(dialog, "entity", None)
    return {
        "id": int(dialog.id),
        "title": str(getattr(dialog, "name", "") or getattr(dialog, "title", "") or ""),
        "username": str(getattr(entity, "username", None) or ""),
        "kind": _dialog_kind(dialog),
        "unread_count": int(getattr(dialog, "unread_count", 0) or 0),
        "entity": entity,
    }


async def _resolve_entity(client: Any, chat: str) -> Any:
    raw = (chat or "").strip()
    if not raw:
        raise ValueError("Missing `--chat` target.")

    # Direct resolution for numeric IDs, @usernames, or t.me URLs
    if raw.startswith("@") or "t.me/" in raw:
        return await client.get_entity(raw)
    try:
        numeric_id = int(raw)
    except ValueError:
        numeric_id = None
    if numeric_id is not None:
        return await client.get_entity(numeric_id)

    # Fallback: match against user's subscribed dialogs (handles private channels & titles)
    dialogs = [_serialize_dialog(d) async for d in client.iter_dialogs()]
    matched = select_dialog_match(dialogs, raw)
    return matched["entity"]


def _prompt_secret_or_text(prompt_text: str, *, secret: bool = False) -> str:
    import shutil
    import subprocess
    import sys

    if sys.stdin.isatty():
        return (getpass.getpass(prompt_text) if secret else input(prompt_text)).strip()
    ask_gui = Path("~/.local/bin/ask-gui").expanduser()
    if ask_gui.exists():
        proc = subprocess.run([str(ask_gui), prompt_text], capture_output=True, text=True)
        if proc.returncode == 0 and proc.stdout.strip():
            return proc.stdout.strip()
    if shutil.which("zenity"):
        cmd = ["zenity", "--entry", "--title=Telegram Login", f"--text={prompt_text}"]
        if secret:
            cmd.append("--hide-text")
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode == 0 and proc.stdout.strip():
            return proc.stdout.strip()
    raise RuntimeError(f"Non-interactive terminal and GUI prompt unavailable for: {prompt_text}")


def _write_qr_png(url: str, png_path: Path) -> bool:
    try:
        import qrcode  # type: ignore[import-not-found]
    except ImportError:
        return False
    qr = qrcode.QRCode(border=2, box_size=10)
    qr.add_data(url)
    qr.make(fit=True)
    img = qr.make_image(fill_color="black", back_color="white")
    png_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(png_path)
    return True


async def _auth_async(
    creds: Mapping[str, Any],
    *,
    use_qr: bool = False,
    timeout_seconds: int = 180,
    print_session_string: bool = False,
    qr_png: str | None = None,
) -> dict[str, Any]:
    _TelegramClient, errors, _types, _StringSession = _import_telethon()
    import shutil
    import subprocess
    import time

    client = _build_client(creds)
    await client.connect()
    viewer_proc: Any = None
    try:
        if not await client.is_user_authorized():
            if use_qr:
                qr_login = await client.qr_login()
                png_target = Path(
                    os.path.expanduser(qr_png or "/tmp/opencode/telegram_qr.png")
                )
                deadline = time.monotonic() + timeout_seconds
                while True:
                    print(
                        "Scan this Telegram QR (Telegram app -> Settings -> Devices -> Link Desktop Device):",
                        flush=True,
                    )
                    print(qr_login.url, flush=True)
                    if _write_qr_png(qr_login.url, png_target):
                        print(f"QR image saved: {png_target}", flush=True)
                        if viewer_proc is None and (os.environ.get("DISPLAY") or ":1"):
                            env = {**os.environ, "DISPLAY": os.environ.get("DISPLAY") or ":1"}
                            viewer = shutil.which("eog") or shutil.which("display") or shutil.which("xdg-open")
                            if viewer:
                                viewer_proc = subprocess.Popen(
                                    [viewer, str(png_target)],
                                    env=env,
                                    stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL,
                                )
                    try:
                        import qrcode  # type: ignore[import-not-found]
                        qr = qrcode.QRCode(border=1)
                        qr.add_data(qr_login.url)
                        qr.make(fit=True)
                        qr.print_ascii(invert=True)
                    except ImportError:
                        pass

                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError(f"Telegram QR login timed out after {timeout_seconds}s.")
                    try:
                        await qr_login.wait(timeout=min(25.0, remaining))
                        break
                    except asyncio.TimeoutError:
                        if time.monotonic() >= deadline:
                            raise TimeoutError(f"Telegram QR login timed out after {timeout_seconds}s.")
                        await qr_login.recreate()
                    except errors.SessionPasswordNeededError:
                        pw = _prompt_secret_or_text("Telegram 2FA password:", secret=True)
                        await client.sign_in(password=pw)
                        break
            else:
                phone = (
                    str(creds.get("phone") or "").strip()
                    or _prompt_secret_or_text("Telegram phone (e.g. +91...):")
                )
                await client.send_code_request(phone)
                code = _prompt_secret_or_text("Telegram login code:")
                try:
                    await client.sign_in(phone=phone, code=code)
                except errors.SessionPasswordNeededError:
                    pw = _prompt_secret_or_text("Telegram 2FA password:", secret=True)
                    await client.sign_in(password=pw)

        me = await client.get_me()
        out = {
            "id": int(me.id),
            "username": getattr(me, "username", None) or "",
            "first_name": getattr(me, "first_name", None) or "",
            "last_name": getattr(me, "last_name", None) or "",
            "phone": getattr(me, "phone", None) or "",
        }
        if print_session_string:
            from telethon.sessions import StringSession
            out["session_string"] = StringSession.save(client.session)
        return out
    finally:
        if viewer_proc is not None:
            try:
                viewer_proc.terminate()
            except OSError:
                pass
        await client.disconnect()
        if creds.get("session_file"):
            _chmod_0600(creds["session_file"])


async def _whoami_async(creds: Mapping[str, Any]) -> dict[str, Any]:
    client = _build_client(creds)
    await client.connect()
    try:
        if not await client.is_user_authorized():
            raise RuntimeError(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first."
            )
        me = await client.get_me()
        return {
            "id": int(me.id),
            "username": getattr(me, "username", None) or "",
            "first_name": getattr(me, "first_name", None) or "",
            "last_name": getattr(me, "last_name", None) or "",
            "phone": getattr(me, "phone", None) or "",
        }
    finally:
        await client.disconnect()


async def _dialogs_async(
    creds: Mapping[str, Any],
    *,
    query: str | None = None,
    channels_only: bool = False,
    limit: int = 100,
) -> list[dict[str, Any]]:
    client = _build_client(creds)
    await client.connect()
    try:
        if not await client.is_user_authorized():
            raise RuntimeError(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first."
            )
        q_lower = (query or "").strip().lower()
        results: list[dict[str, Any]] = []
        iter_limit = None if (q_lower or channels_only or limit <= 0) else limit
        async for d in client.iter_dialogs(limit=iter_limit):
            rec = _serialize_dialog(d)
            rec.pop("entity", None)
            if channels_only and rec["kind"] != "channel":
                continue
            if q_lower and (
                q_lower not in rec["title"].lower() and q_lower not in rec["username"].lower()
            ):
                continue
            results.append(rec)
            if limit > 0 and len(results) >= limit:
                break
        return results
    finally:
        await client.disconnect()


async def _iter_filtered_messages(
    client: Any,
    entity: Any,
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
) -> list[tuple[Any, dict[str, Any] | None]]:
    after_dt = _parse_date_bound(after, end_of_day=False)
    before_dt = _parse_date_bound(before, end_of_day=True)

    kwargs: dict[str, Any] = {}
    if search:
        kwargs["search"] = search
    if min_id and min_id > 0:
        kwargs["min_id"] = min_id
    if max_id and max_id > 0:
        kwargs["max_id"] = max_id
    if before_dt is not None:
        kwargs["offset_date"] = before_dt

    collected: list[tuple[Any, dict[str, Any] | None]] = []
    async for msg in client.iter_messages(entity, **kwargs):
        msg_dt = getattr(msg, "date", None)
        if msg_dt is not None:
            if msg_dt.tzinfo is None:
                msg_dt = msg_dt.replace(tzinfo=dt.timezone.utc)
            if before_dt is not None and msg_dt > before_dt:
                continue
            if after_dt is not None and msg_dt < after_dt:
                break

        doc_info = extract_document_info(msg)
        if pdfs_only or extensions:
            if not matches_extension_filter(doc_info, pdfs_only=pdfs_only, extensions=extensions):
                continue
        elif media_only and doc_info is None:
            continue

        collected.append((msg, doc_info))
        if limit > 0 and len(collected) >= limit:
            break
    return collected


def _serialize_message(msg: Any, doc_info: Mapping[str, Any] | None) -> dict[str, Any]:
    msg_dt = getattr(msg, "date", None)
    return {
        "id": int(msg.id),
        "date": msg_dt.isoformat() if msg_dt is not None else "",
        "sender_id": getattr(msg, "sender_id", None),
        "text": getattr(msg, "raw_text", None) or getattr(msg, "message", None) or "",
        "document": dict(doc_info) if doc_info else None,
    }


async def _messages_async(
    creds: Mapping[str, Any],
    *,
    chat: str,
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
) -> list[dict[str, Any]]:
    client = _build_client(creds)
    await client.connect()
    try:
        if not await client.is_user_authorized():
            raise RuntimeError(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first."
            )
        entity = await _resolve_entity(client, chat)
        eff_min_id = min_id
        eff_after = after
        if state_file and eff_min_id <= 0 and not eff_after:
            state = load_sync_state(state_file)
            _k, entry = _resolve_chat_state_entry(state, _entity_chat_keys(entity, chat))
            eff_min_id = int(entry.get("last_message_id") or 0)
            if eff_min_id <= 0 and entry.get("last_message_date"):
                eff_after = str(entry["last_message_date"])
        pairs = await _iter_filtered_messages(
            client,
            entity,
            search=search,
            limit=limit,
            min_id=eff_min_id,
            max_id=max_id,
            after=eff_after,
            before=before,
            pdfs_only=pdfs_only,
            media_only=media_only,
            extensions=extensions,
        )
        return [_serialize_message(m, d) for m, d in pairs]
    finally:
        await client.disconnect()


async def _download_media_with_watchdog(
    client: Any,
    msg: Any,
    part_path: Path,
    *,
    stall_timeout: float = 120.0,
    file_timeout: float | None = None,
    poll_interval: float = 10.0,
) -> Any:
    """Download one document, aborting if no bytes arrive for `stall_timeout` seconds.

    Telethon's `download_media` can block forever on a half-open TCP connection
    (no data, no error). This watchdog cancels the transfer when progress stalls
    or an optional absolute `file_timeout` expires.
    """
    loop = asyncio.get_running_loop()
    state = {"last": loop.time(), "bytes": 0, "total": 0}

    def _on_progress(received: int, total: int | None) -> None:
        state["last"] = loop.time()
        state["bytes"] = int(received or 0)
        state["total"] = int(total or 0)

    task = asyncio.ensure_future(
        client.download_media(msg, file=str(part_path), progress_callback=_on_progress)
    )
    deadline = loop.time() + file_timeout if file_timeout else None
    try:
        while True:
            done, _ = await asyncio.wait({task}, timeout=poll_interval)
            if task in done:
                return task.result()
            now = loop.time()
            if now - state["last"] > stall_timeout:
                raise TimeoutError(
                    f"no progress for {stall_timeout:.0f}s "
                    f"(stuck at {state['bytes'] / 1024 ** 2:.1f} MiB)"
                )
            if deadline is not None and now > deadline:
                raise TimeoutError(
                    f"exceeded total timeout of {file_timeout:.0f}s "
                    f"({state['bytes'] / 1024 ** 2:.1f} MiB done)"
                )
    finally:
        if not task.done():
            task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await task


async def _download_async(
    creds: Mapping[str, Any],
    *,
    chat: str,
    out_dir: str | Path,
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
) -> dict[str, Any]:
    client = _build_client(creds)
    await client.connect()
    try:
        if not await client.is_user_authorized():
            raise RuntimeError(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first."
            )
        entity = await _resolve_entity(client, chat)
        chat_keys = _entity_chat_keys(entity, chat)
        eff_min_id = min_id
        eff_after = after
        if state_file and eff_min_id <= 0 and not eff_after:
            state = load_sync_state(state_file)
            _k, entry = _resolve_chat_state_entry(state, chat_keys)
            eff_min_id = int(entry.get("last_message_id") or 0)
            if eff_min_id <= 0 and entry.get("last_message_date"):
                eff_after = str(entry["last_message_date"])
        pairs = await _iter_filtered_messages(
            client,
            entity,
            search=search,
            limit=limit,
            min_id=eff_min_id,
            max_id=max_id,
            after=eff_after,
            before=before,
            pdfs_only=pdfs_only,
            media_only=True,
            extensions=extensions,
        )

        dest_dir = Path(os.path.expanduser(str(out_dir)))
        if not dry_run:
            dest_dir.mkdir(parents=True, exist_ok=True)

        downloaded = 0
        skipped = 0
        records: list[dict[str, Any]] = []

        for msg, doc_info in pairs:
            if not doc_info:
                continue
            target_path, already_exists = plan_download_path(
                dest_dir,
                doc_info["filename"],
                int(msg.id),
                expected_size=int(doc_info.get("size_bytes") or 0),
            )
            rec = _serialize_message(msg, doc_info)
            rec["local_path"] = str(target_path)

            if already_exists:
                rec["status"] = "skipped_existing"
                skipped += 1
                records.append(rec)
                continue

            if dry_run:
                rec["status"] = "would_download"
                records.append(rec)
                continue

            part_path = target_path.with_name(target_path.name + ".part")
            saved = None
            last_error: str | None = None
            for attempt in range(1, max(1, retries) + 1):
                if part_path.exists():
                    part_path.unlink()
                try:
                    if not client.is_connected():
                        await client.connect()
                    saved = await _download_media_with_watchdog(
                        client,
                        msg,
                        part_path,
                        stall_timeout=stall_timeout,
                        file_timeout=file_timeout,
                    )
                    break
                except Exception as exc:  # noqa: BLE001 - retries cover network/flood/stall errors
                    last_error = f"{type(exc).__name__}: {exc}"
                    if attempt < retries:
                        await asyncio.sleep(5 * attempt)
            if saved and Path(saved).exists():
                Path(saved).replace(target_path)
                rec["status"] = "downloaded"
                downloaded += 1
            else:
                if part_path.exists():
                    part_path.unlink()
                rec["status"] = "empty_or_failed"
                if last_error:
                    rec["error"] = last_error
            records.append(rec)

        manifest_path: str | None = None
        if write_manifest and not dry_run:
            mpath = dest_dir / "manifest.json"
            mpath.write_text(json.dumps(records, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            manifest_path = str(mpath)

        sync_entry: dict[str, Any] | None = None
        if state_file and not dry_run and records:
            title = str(getattr(entity, "title", None) or chat)
            sync_entry = update_sync_state_from_records(
                state_file, chat_keys, records, title=title
            )

        return {
            "chat": chat,
            "out_dir": str(dest_dir),
            "matched": len(records),
            "downloaded": downloaded,
            "skipped": skipped,
            "manifest_path": manifest_path,
            "sync_state": sync_entry,
            "items": records,
        }
    finally:
        await client.disconnect()


async def _send_async(
    creds: Mapping[str, Any],
    *,
    chat: str,
    text: str,
    reply_to: int | None = None,
) -> dict[str, Any]:
    client = _build_client(creds)
    await client.connect()
    try:
        if not await client.is_user_authorized():
            raise RuntimeError(
                "Telegram session is not authorized yet. Run `python -m curation_utils.social.telegram auth` first."
            )
        entity = await _resolve_entity(client, chat)
        sent = await client.send_message(entity, text, reply_to=reply_to)
        return {"id": int(sent.id), "chat": chat}
    finally:
        await client.disconnect()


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
    """Synchronously list Telegram dialogs/channels matching `query`."""
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return asyncio.run(_dialogs_async(creds, query=query, channels_only=channels_only, limit=limit))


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
    """Synchronously read/search messages from a Telegram chat or channel."""
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return asyncio.run(
        _messages_async(
            creds,
            chat=chat,
            search=search,
            limit=limit,
            min_id=min_id,
            max_id=max_id,
            after=after,
            before=before,
            pdfs_only=pdfs_only,
            media_only=media_only,
            extensions=extensions,
            state_file=state_file,
        )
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
    """Synchronously download attachments (e.g. Granthamala PDFs) from a Telegram chat/channel."""
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return asyncio.run(
        _download_async(
            creds,
            chat=chat,
            out_dir=out_dir,
            search=search,
            limit=limit,
            min_id=min_id,
            max_id=max_id,
            after=after,
            before=before,
            pdfs_only=pdfs_only,
            extensions=extensions,
            write_manifest=write_manifest,
            dry_run=dry_run,
            state_file=state_file,
            retries=retries,
            stall_timeout=stall_timeout,
            file_timeout=file_timeout,
        )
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
    """Synchronously send a message via MTProto user session."""
    creds = resolve_credentials(
        api_id=api_id, api_hash=api_hash, session_file=session_file, tokens_toml=tokens_toml
    )
    return asyncio.run(_send_async(creds, chat=chat, text=text, reply_to=reply_to))


def _format_size(size_bytes: int) -> str:
    if size_bytes >= 1024 * 1024:
        return f"{size_bytes / (1024 * 1024):.1f} MiB"
    if size_bytes >= 1024:
        return f"{size_bytes / 1024:.1f} KiB"
    return f"{size_bytes} B"


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Telegram MTProto user client & channel PDF downloader CLI")
    parser.add_argument("--tokens-toml", default=None, help="Path to tokens.toml")
    parser.add_argument("--session-file", default=None, help="Path to Telethon .session file")
    parser.add_argument("--api-id", default=None, help="Telegram API ID (my.telegram.org)")
    parser.add_argument("--api-hash", default=None, help="Telegram API Hash (my.telegram.org)")
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth", help="Authenticate Telegram user session (phone+OTP or --qr)")
    auth_p.add_argument("--phone", default=None, help="Phone number in international format (+91...)")
    auth_p.add_argument("--qr", action="store_true", help="Authenticate via QR code instead of SMS/OTP")
    auth_p.add_argument("--timeout", type=int, default=120, help="QR login wait timeout in seconds")
    auth_p.add_argument("--print-session-string", action="store_true", help="Print StringSession after login")

    sub.add_parser("whoami", help="Verify cached Telegram MTProto session")

    dlg_p = sub.add_parser("dialogs", help="List Telegram chats, groups, and channels")
    dlg_p.add_argument("--query", default=None, help="Case-insensitive filter on title or @username")
    dlg_p.add_argument("--channels-only", action="store_true", help="Show broadcast channels only")
    dlg_p.add_argument("--limit", type=int, default=100, help="Maximum dialogs to show (0 for all)")
    dlg_p.add_argument("--json", action="store_true", help="Emit JSON output")

    msg_p = sub.add_parser("messages", help="Read/search messages in a Telegram chat or channel")
    msg_p.add_argument("--chat", required=True, help="Channel/chat title, @username, t.me URL, or numeric ID")
    msg_p.add_argument("--search", default=None, help="Search query inside chat")
    msg_p.add_argument("--limit", type=int, default=30, help="Max messages to return (0 for all)")
    msg_p.add_argument("--pdfs-only", action="store_true", help="Only messages with PDF attachments")
    msg_p.add_argument("--media-only", action="store_true", help="Only messages with document/file attachments")
    msg_p.add_argument("--ext", default="", help="Comma-separated extensions to include (e.g. .pdf,.epub)")
    msg_p.add_argument("--min-id", type=int, default=0, help="Minimum message ID (exclusive)")
    msg_p.add_argument("--max-id", type=int, default=0, help="Maximum message ID (exclusive)")
    msg_p.add_argument("--after", default=None, help="Include messages on/after YYYY-MM-DD")
    msg_p.add_argument("--before", default=None, help="Include messages on/before YYYY-MM-DD")
    msg_p.add_argument("--state-file", default=None, help="JSON sync-state file tracking last_message_id / last_message_date")
    msg_p.add_argument("--json", action="store_true", help="Emit JSON output")

    dl_p = sub.add_parser("download", help="Download documents/PDFs from a Telegram channel or chat")
    dl_p.add_argument("--chat", required=True, help="Channel/chat title, @username, t.me URL, or numeric ID")
    dl_p.add_argument("--out-dir", required=True, help="Destination directory for downloaded files")
    dl_p.add_argument("--pdfs-only", action="store_true", help="Download PDF documents only")
    dl_p.add_argument("--ext", default="", help="Comma-separated extensions to include (e.g. .pdf,.djvu)")
    dl_p.add_argument("--search", default=None, help="Optional search filter")
    dl_p.add_argument("--limit", type=int, default=0, help="Max matching files to process (0 for all)")
    dl_p.add_argument("--min-id", type=int, default=0, help="Minimum message ID (exclusive)")
    dl_p.add_argument("--max-id", type=int, default=0, help="Maximum message ID (exclusive)")
    dl_p.add_argument("--after", default=None, help="Include messages on/after YYYY-MM-DD")
    dl_p.add_argument("--before", default=None, help="Include messages on/before YYYY-MM-DD")
    dl_p.add_argument("--state-file", default=None, help="JSON sync-state file to resume from and update on download")
    dl_p.add_argument("--no-manifest", action="store_true", help="Skip writing manifest.json")
    dl_p.add_argument("--dry-run", action="store_true", help="List matching files without downloading")
    dl_p.add_argument("--retries", type=int, default=3, help="Retry attempts per file (default: 3)")
    dl_p.add_argument(
        "--stall-timeout",
        type=float,
        default=120.0,
        help="Abort a transfer if no bytes arrive for this many seconds (default: 120)",
    )
    dl_p.add_argument(
        "--file-timeout",
        type=float,
        default=None,
        help="Optional absolute per-file download timeout in seconds",
    )

    send_p = sub.add_parser("send", help="Send a message to a Telegram chat (or --dry-run preview)")
    send_p.add_argument("--chat", required=True, help="Target chat title, @username, or numeric ID")
    send_p.add_argument("--body-file", required=True, help="UTF-8 message file or '-' for stdin")
    send_p.add_argument("--reply-to", type=int, default=None, help="Optional message ID to reply to")
    send_p.add_argument("--llm-name", default=None, help="Prepend agent attribution with LLM name")
    send_p.add_argument("--prompt", default=None, help="User prompt summary for agent attribution")
    send_p.add_argument("--dry-run", action="store_true", help="Preview message without sending")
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
        me = asyncio.run(
            _auth_async(
                creds,
                use_qr=args.qr,
                timeout_seconds=args.timeout,
                print_session_string=args.print_session_string,
            )
        )
        print(
            f"Authenticated Telegram user: {me['first_name']} {me['last_name']} "
            f"(@{me['username'] or '-'}, id={me['id']})"
        )
        if me.get("session_string"):
            print("session_string:", me["session_string"])
        return 0

    if args.command == "whoami":
        me = asyncio.run(_whoami_async(creds))
        print(
            f"Telegram account: {me['first_name']} {me['last_name']} "
            f"(@{me['username'] or '-'}, id={me['id']})"
        )
        return 0

    if args.command == "dialogs":
        rows = asyncio.run(
            _dialogs_async(
                creds,
                query=args.query,
                channels_only=args.channels_only,
                limit=args.limit,
            )
        )
        if args.json:
            print(json.dumps(rows, ensure_ascii=False, indent=2))
            return 0
        for r in rows:
            uname = f"@{r['username']}" if r["username"] else "-"
            print(f"{r['id']}\t{r['kind']}\t{uname}\tunread={r['unread_count']}\t{r['title']}")
        return 0

    if args.command == "messages":
        exts = [e for e in args.ext.split(",") if e.strip()]
        rows = asyncio.run(
            _messages_async(
                creds,
                chat=args.chat,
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
        res = asyncio.run(
            _download_async(
                creds,
                chat=args.chat,
                out_dir=args.out_dir,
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
