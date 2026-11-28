from email import policy
from email.parser import BytesParser
import base64

import pytest

from curation_utils.google import gmail


def test_normalize_reply_subject():
    assert gmail.normalize_reply_subject("New tools") == "Re: New tools"
    assert gmail.normalize_reply_subject("Re: New tools") == "Re: New tools"
    assert gmail.normalize_reply_subject("re: Already prefixed") == "re: Already prefixed"


def test_merge_references_deduplicates_preserving_order():
    merged = gmail.merge_references("<a@example.com> <b@example.com>", "<c@example.com>")
    assert merged == "<a@example.com> <b@example.com> <c@example.com>"
    assert gmail.merge_references("<a@example.com> <b@example.com>", "<b@example.com>") == (
        "<a@example.com> <b@example.com>"
    )


def test_build_message_payload_threaded_reply_utf8():
    parent = {
        "id": "msg-1",
        "threadId": "thr-99",
        "subject": "वेदाः diff tools",
        "message_id": "<parent123@mail.gmail.com>",
        "references": "<root@mail.gmail.com>",
    }
    msg, payload = gmail.build_message_payload(
        to="sanskrit-programmers@googlegroups.com",
        subject=None,
        body="namaste — अस्ति इति ↔ अस्तीति",
        reply_to=parent,
    )
    assert payload["threadId"] == "thr-99"
    assert msg["Subject"] == "Re: वेदाः diff tools"
    assert msg["In-Reply-To"] == "<parent123@mail.gmail.com>"
    assert msg["References"] == "<root@mail.gmail.com> <parent123@mail.gmail.com>"

    raw_bytes = base64.urlsafe_b64decode(payload["raw"].encode("ascii"))
    parsed = BytesParser(policy=policy.default).parsebytes(raw_bytes)
    assert parsed["To"] == "sanskrit-programmers@googlegroups.com"
    assert "अस्तीति" in parsed.get_content()


def test_default_token_file_uses_gmail_tokens_beside_key(monkeypatch, tmp_path):
    monkeypatch.delenv("GMAIL_TOKEN_PATH", raising=False)
    key_path = tmp_path / "ocr_app_oauth.json"
    assert gmail.default_token_file(key_path) == str(tmp_path / "gmail_tokens.json")

    monkeypatch.setenv("GMAIL_TOKEN_PATH", str(tmp_path / "custom.json"))
    assert gmail.default_token_file(key_path) == str(tmp_path / "custom.json")


def test_prepend_agent_attribution_formats_and_avoids_duplicate():
    text = gmail.prepend_agent_attribution(
        "namaste,\nhello",
        llm_name="Gemini 4 Hydrogen",
        prompt="send\n  summary",
    )
    assert text.startswith(
        "Sent by Gemini 4 Hydrogen on behest of vishvAsa's prompt - {send summary}\n\nnamaste,"
    )
    assert gmail.prepend_agent_attribution(text, llm_name="Gemini 4 Hydrogen", prompt="send summary") == text


def test_format_agent_attribution_rejects_harness_names():
    for harness in ("Antigravity", "OpenCode", "copilot", "IntelliJ Air"):
        with pytest.raises(ValueError, match="harness/client name"):
            gmail.format_agent_attribution(harness, "send summary")


def test_cli_send_dry_run_prepends_llm_attribution(tmp_path, monkeypatch, capsys):
    body_file = tmp_path / "msg.txt"
    body_file.write_text("Updated svara dicts.", encoding="utf-8")
    monkeypatch.setattr(gmail, "build_service", lambda **kwargs: object())
    rc = gmail.main(
        [
            "send",
            "--to",
            "sanskrit-programmers@googlegroups.com",
            "--subject",
            "Test subject",
            "--body-file",
            str(body_file),
            "--llm-name",
            "Gemini 4 Hydrogen",
            "--prompt",
            "send update",
            "--dry-run",
        ]
    )
    assert rc == 0
    out = capsys.readouterr().out
    assert "Sent by Gemini 4 Hydrogen on behest of vishvAsa's prompt - {send update}\n\nUpdated svara dicts." in out
