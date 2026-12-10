import json
import pathlib
import stat
import threading
import time
import urllib.request

import pytest

from curation_utils.social import _oauth, instagram, linkedin, telegram, x_post


def test_pkce_pair_and_authorize_url():
    verifier, challenge = _oauth.generate_pkce_pair()
    assert len(verifier) >= 43
    assert "=" not in challenge
    url = _oauth.build_authorize_url(
        "https://example.com/auth",
        {"response_type": "code", "client_id": "abc", "empty": ""},
    )
    assert url == "https://example.com/auth?response_type=code&client_id=abc"


def test_save_json_cache_and_load_toml_section(tmp_path):
    toml_file = tmp_path / "tokens.toml"
    toml_file.write_text('[linkedin]\ngen = "WPL_AP1.secret"\nclient_id = "cid123"\n', encoding="utf-8")
    sec = _oauth.load_toml_section("linkedin", tokens_toml=str(toml_file))
    assert sec["client_id"] == "cid123"
    assert _oauth.load_toml_section("missing", tokens_toml=str(toml_file)) == {}

    cache_file = tmp_path / "social" / "tok.json"
    saved = _oauth.save_json_cache(str(cache_file), {"access_token": "tok123"})
    assert stat.S_IMODE(cache_file.stat().st_mode) == 0o600
    assert _oauth.load_json_cache(saved) == {"access_token": "tok123"}


def test_localhost_oauth_callback_roundtrip_and_state_mismatch():
    redirect_uri = "http://127.0.0.1:18765/callback"

    def hit_callback(query: str) -> None:
        time.sleep(0.15)
        with urllib.request.urlopen(f"{redirect_uri}?{query}", timeout=3):
            pass

    t = threading.Thread(target=hit_callback, args=("code=authcode99&state=st1",), daemon=True)
    t.start()
    code = _oauth.run_localhost_oauth_callback(
        "https://example.com/auth", redirect_uri, expected_state="st1", timeout_seconds=5, open_browser=False
    )
    t.join(timeout=2)
    assert code == "authcode99"

    assert _oauth.extract_code_from_input(
        "http://localhost:8765/callback?code=AQT123&state=xyz", expected_state="xyz"
    ) == "AQT123"
    assert _oauth.extract_code_from_input("AQTraw") == "AQTraw"


def test_linkedin_credentials_and_post_payload(tmp_path):
    toml_missing = tmp_path / "missing.toml"
    toml_missing.write_text('[linkedin]\ngen = "WPL_AP1.only_secret"\n', encoding="utf-8")
    with pytest.raises(RuntimeError, match="client_id"):
        linkedin.resolve_app_credentials(tokens_toml=str(toml_missing))

    toml_ok = tmp_path / "ok.toml"
    toml_ok.write_text('[linkedin]\ngen = "WPL_AP1.sec"\nclient_id = "li_id"\n', encoding="utf-8")
    cid, csec, redir = linkedin.resolve_app_credentials(tokens_toml=str(toml_ok))
    assert (cid, csec, redir) == ("li_id", "WPL_AP1.sec", linkedin.DEFAULT_REDIRECT_URI)

    headers, body = linkedin.build_post_request("urn:li:person:abc", "Hello Sanskrit!", api_version="202610")
    assert headers["Linkedin-Version"] == "202610"
    assert headers["X-Restli-Protocol-Version"] == "2.0.0"
    assert body["author"] == "urn:li:person:abc"
    assert body["commentary"] == "Hello Sanskrit!"


def test_x_post_payload_and_sessions(tmp_path):
    payload = x_post.build_post_payload("Testing X post", reply_to_id="12345")
    assert payload == {"text": "Testing X post", "reply": {"in_reply_to_tweet_id": "12345"}}

    tok_file = tmp_path / "x.json"
    tok_file.write_text(json.dumps({"access_token": "xbearer", "expires_at": int(time.time()) + 3600}))
    kind, cred = x_post.build_session(token_file=str(tok_file))
    assert (kind, cred) == ("oauth2", "xbearer")

    oauth1_file = tmp_path / "oauth1.json"
    oauth1_file.write_text(
        json.dumps(
            {
                "consumer_api_key": "ck",
                "consumer_api_secret_key": "cs",
                "access_token": "at",
                "access_token_secret": "ats",
            }
        )
    )
    kind1, sess = x_post.build_session(oauth1_json=str(oauth1_file))
    assert kind1 == "oauth1"
    assert sess is not None

    x_toml = tmp_path / "x.toml"
    x_toml.write_text(
        '[x.gen]\napi_key = "ak"\napi_key_sec = "aks"\naccess_token = "uat"\naccess_token_sec = "uats"\n',
        encoding="utf-8",
    )
    kind_toml, sess_toml = x_post.build_session(token_file=str(tmp_path / "none.json"), tokens_toml=str(x_toml))
    assert kind_toml == "oauth1"
    assert sess_toml is not None


def test_instagram_validation_and_dry_run(tmp_path, capsys):
    with pytest.raises(ValueError, match="https://"):
        instagram.validate_media_params("http://example.com/a.png", "hi")
    params = instagram.validate_media_params("https://example.com/a.png", "Diff tools!")
    assert params == {"image_url": "https://example.com/a.png", "caption": "Diff tools!"}

    body_file = tmp_path / "caption.txt"
    body_file.write_text("Intro to diff_san", encoding="utf-8")
    rc = instagram.main(
        [
            "post",
            "--image-url",
            "https://example.com/shot.png",
            "--body-file",
            str(body_file),
            "--llm-name",
            "Gemini 4 Hydrogen",
            "--prompt",
            "post ig",
            "--dry-run",
        ]
    )
    assert rc == 0
    out = capsys.readouterr().out
    assert "Sent by Gemini 4 Hydrogen on behest of vishvAsa's prompt - {post ig}" in out


def test_load_toml_section_survives_broken_sibling_section(tmp_path):
    toml_file = tmp_path / "tokens.toml"
    toml_file.write_text(
        '[broken]\nbad key with spaces = "x"\n\n'
        '[telegram]\nbotfather_http = "bot123"\napi_id = 123456\napi_hash = "hashxyz"\n',
        encoding="utf-8",
    )
    sec = _oauth.load_toml_section("telegram", tokens_toml=str(toml_file))
    assert sec["api_id"] == 123456
    assert sec["api_hash"] == "hashxyz"


def test_telegram_credentials_dialog_selection_and_pdf_helpers(tmp_path):
    toml_missing = tmp_path / "missing_tg.toml"
    toml_missing.write_text('[telegram]\nbotfather_http = "123:ABC"\n', encoding="utf-8")
    with pytest.raises(RuntimeError, match="botfather_http"):
        telegram.resolve_credentials(tokens_toml=str(toml_missing))

    toml_ok = tmp_path / "ok_tg.toml"
    toml_ok.write_text('[telegram]\napi_id = 987654\napi_hash = "deadbeef"\n', encoding="utf-8")
    creds = telegram.resolve_credentials(tokens_toml=str(toml_ok), session_file=str(tmp_path / "tg.session"))
    assert creds["api_id"] == 987654
    assert creds["api_hash"] == "deadbeef"
    assert creds["session_file"].endswith("tg.session")

    toml_bhata = tmp_path / "bhata_tg.toml"
    toml_bhata.write_text('[telegram]\nbhaTa_api_id = "112233"\nbhaTa_api_hash = "cafe"\n', encoding="utf-8")
    creds_b = telegram.resolve_credentials(tokens_toml=str(toml_bhata), session_file=str(tmp_path / "tg2.session"))
    assert creds_b["api_id"] == 112233
    assert creds_b["api_hash"] == "cafe"

    dialogs = [
        {"id": -100111, "title": "Granthamala", "username": "granthamala_pdfs", "kind": "channel"},
        {"id": -100222, "title": "Sanskrit Discussion", "username": "", "kind": "supergroup"},
    ]
    assert telegram.select_dialog_match(dialogs, "granthamala")["id"] == -100111
    assert telegram.select_dialog_match(dialogs, "@granthamala_pdfs")["id"] == -100111
    assert telegram.select_dialog_match(dialogs, "-100222")["id"] == -100222

    class _Attr:
        def __init__(self, file_name):
            self.file_name = file_name

    class _Doc:
        mime_type = "application/pdf"
        size = 2048
        attributes = [_Attr("ग्रन्थमाला/Rigveda_1.pdf")]

    class _Msg:
        id = 42
        document = _Doc()
        file = None

    doc_info = telegram.extract_document_info(_Msg())
    assert doc_info is not None
    assert doc_info["filename"] == "Rigveda_1.pdf"
    assert telegram.is_pdf_document(doc_info) is True
    assert telegram.matches_extension_filter(doc_info, pdfs_only=True) is True

    out_dir = tmp_path / "pdfs"
    out_dir.mkdir()
    existing = out_dir / "Rigveda_1.pdf"
    existing.write_bytes(b"x" * 2048)
    path_same, skip = telegram.plan_download_path(out_dir, "Rigveda_1.pdf", 42, expected_size=2048)
    assert skip is True
    assert path_same == existing

    path_diff, skip2 = telegram.plan_download_path(out_dir, "Rigveda_1.pdf", 99, expected_size=4096)
    assert skip2 is False
    assert path_diff.name == "Rigveda_1__99.pdf"


def test_telegram_download_watchdog_aborts_stalled_transfer():
    import asyncio

    class _StallingClient:
        async def download_media(self, msg, file, progress_callback=None):
            await asyncio.sleep(3600)
            return file

    async def _run():
        with pytest.raises(TimeoutError):
            await telegram._download_media_with_watchdog(
                _StallingClient(),
                object(),
                pathlib.Path("/tmp/never-written.part"),
                stall_timeout=0.2,
                poll_interval=0.05,
            )

    asyncio.run(_run())


def test_telegram_download_and_send_dry_run(tmp_path, monkeypatch, capsys):
    import datetime as dt

    class _FakeDialog:
        def __init__(self, did, title, username):
            self.id = did
            self.name = title
            self.title = title
            self.is_channel = True
            self.is_group = False
            self.is_user = False
            self.unread_count = 0
            self.entity = type("_Ent", (), {"username": username, "megagroup": False})()

    class _FakeFile:
        def __init__(self, name, mime, size):
            self.name = name
            self.mime_type = mime
            self.size = size
            self.ext = "." + name.rsplit(".", 1)[-1]

    class _FakeMsg:
        def __init__(self, mid, date, text, file_obj):
            self.id = mid
            self.date = date
            self.sender_id = 1
            self.raw_text = text
            self.message = text
            self.document = file_obj
            self.file = file_obj

    class _FakeClient:
        def is_connected(self):
            return True

        async def connect(self):
            return None

        async def disconnect(self):
            return None

        async def is_user_authorized(self):
            return True

        async def iter_dialogs(self, limit=None):
            yield _FakeDialog(-100777, "Granthamala", "granthamala_ch")

        async def iter_messages(self, entity, **kwargs):
            yield _FakeMsg(
                10,
                dt.datetime(2026, 12, 1, 10, 0, tzinfo=dt.timezone.utc),
                "Book 1 PDF",
                _FakeFile("book1.pdf", "application/pdf", 12),
            )
            yield _FakeMsg(
                9,
                dt.datetime(2026, 11, 30, 10, 0, tzinfo=dt.timezone.utc),
                "Cover image",
                _FakeFile("cover.jpg", "image/jpeg", 5),
            )

        async def download_media(self, msg, file, progress_callback=None):
            Path = __import__("pathlib").Path
            Path(file).write_bytes(b"PDF-CONTENTS")
            if progress_callback:
                progress_callback(12, 12)
            return file

    monkeypatch.setattr(telegram, "_build_client", lambda creds: _FakeClient())

    toml_ok = tmp_path / "tg.toml"
    toml_ok.write_text('[telegram]\napi_id = 123\napi_hash = "abc"\n', encoding="utf-8")

    out_dir = tmp_path / "granthamala_pdfs"
    res = telegram.download_documents(
        "Granthamala",
        out_dir,
        pdfs_only=True,
        tokens_toml=str(toml_ok),
    )
    assert res["matched"] == 1
    assert res["downloaded"] == 1
    assert (out_dir / "book1.pdf").read_bytes() == b"PDF-CONTENTS"
    assert not (out_dir / "cover.jpg").exists()
    manifest = json.loads((out_dir / "manifest.json").read_text(encoding="utf-8"))
    assert manifest[0]["id"] == 10
    assert manifest[0]["status"] == "downloaded"

    # Re-running skips existing file of matching size
    res2 = telegram.download_documents(
        "Granthamala",
        out_dir,
        pdfs_only=True,
        tokens_toml=str(toml_ok),
    )
    assert res2["downloaded"] == 0
    assert res2["skipped"] == 1

    body_file = tmp_path / "tg_msg.txt"
    body_file.write_text("Namaste!", encoding="utf-8")
    rc = telegram.main(
        [
            "send",
            "--chat",
            "@friend",
            "--body-file",
            str(body_file),
            "--llm-name",
            "Gemini 4 Hydrogen",
            "--prompt",
            "ping",
            "--dry-run",
        ]
    )
    assert rc == 0
    out = capsys.readouterr().out
    assert "=== DRY RUN (not sent) ===" in out
    assert "Sent by Gemini 4 Hydrogen on behest of vishvAsa's prompt - {ping}" in out


def test_telegram_sync_state_incremental(tmp_path, monkeypatch):
    import datetime as dt

    state_file = tmp_path / "telegram_sync_state.json"

    # Simulate partial failure: msg 12 succeeded, msg 15 failed -> watermark holds below 15
    entry = telegram.update_sync_state_from_records(
        state_file,
        ["-100777"],
        [
            {"id": 12, "date": "2026-12-03T10:00:00+00:00", "status": "downloaded"},
            {"id": 15, "date": "2026-12-04T10:00:00+00:00", "status": "empty_or_failed"},
            {"id": 18, "date": "2026-12-05T10:00:00+00:00", "status": "downloaded"},
        ],
        title="Granthamala",
    )
    assert entry["last_message_id"] == 12
    assert entry["last_message_date"] == "2026-12-03T10:00:00+00:00"
    assert entry["failed_ids"] == [15]

    class _FakeDialog:
        def __init__(self, did, title, username):
            self.id = did
            self.name = title
            self.title = title
            self.is_channel = True
            self.is_group = False
            self.is_user = False
            self.unread_count = 0
            self.entity = type("_Ent", (), {"id": did, "title": title, "username": username, "megagroup": False})()

    class _FakeFile:
        def __init__(self, name, mime, size):
            self.name = name
            self.mime_type = mime
            self.size = size
            self.ext = ".pdf"

    class _FakeMsg:
        def __init__(self, mid, date, file_obj):
            self.id = mid
            self.date = date
            self.sender_id = 1
            self.raw_text = f"msg {mid}"
            self.message = f"msg {mid}"
            self.document = file_obj
            self.file = file_obj

    seen_min_ids = []

    class _FakeClient:
        def is_connected(self):
            return True

        async def connect(self):
            return None

        async def disconnect(self):
            return None

        async def is_user_authorized(self):
            return True

        async def iter_dialogs(self, limit=None):
            yield _FakeDialog(-100777, "Granthamala", "granthamala_ch")

        async def iter_messages(self, entity, **kwargs):
            min_id = int(kwargs.get("min_id") or 0)
            seen_min_ids.append(min_id)
            msgs = [
                _FakeMsg(20, dt.datetime(2026, 12, 6, 9, 0, tzinfo=dt.timezone.utc), _FakeFile("new.pdf", "application/pdf", 5)),
                _FakeMsg(12, dt.datetime(2026, 12, 3, 10, 0, tzinfo=dt.timezone.utc), _FakeFile("old.pdf", "application/pdf", 5)),
            ]
            for m in msgs:
                if m.id > min_id:
                    yield m

        async def download_media(self, msg, file, progress_callback=None):
            from pathlib import Path
            Path(file).write_bytes(b"NEW-PDF")
            if progress_callback:
                progress_callback(5, 5)
            return file

    monkeypatch.setattr(telegram, "_build_client", lambda creds: _FakeClient())
    toml_ok = tmp_path / "tg.toml"
    toml_ok.write_text('[telegram]\napi_id = 123\napi_hash = "abc"\n', encoding="utf-8")

    out_dir = tmp_path / "out"
    res = telegram.download_documents(
        "Granthamala",
        out_dir,
        pdfs_only=True,
        state_file=str(state_file),
        tokens_toml=str(toml_ok),
    )
    assert seen_min_ids == [12]
    assert res["matched"] == 1
    assert res["downloaded"] == 1
    assert res["sync_state"]["last_message_id"] == 20
    assert res["sync_state"]["last_message_date"] == "2026-12-06T09:00:00+00:00"
    assert "failed_ids" not in res["sync_state"]
