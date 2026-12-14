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

    doc_info = {
        "filename": telegram.sanitize_filename("ग्रन्थमाला/Rigveda_1.pdf", "msg_42"),
        "mime_type": "application/pdf",
        "size_bytes": 2048,
        "ext": ".pdf",
    }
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


def test_telegram_send_dry_run_and_sync_state(tmp_path, capsys):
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
