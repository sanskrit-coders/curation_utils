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


def test_prepend_review_header_and_idempotency():
    body = "उत्तरम् इदम्।"
    res = gmail.prepend_review_header(body, confidence="HIGH", open_question="How is दन्धनम् derived?")
    assert res == "**Confidence:** HIGH | **Open question:** How is दन्धनम् derived?\n\nउत्तरम् इदम्।"
    assert gmail.prepend_review_header(res, confidence="HIGH", open_question="How is दन्धनम् derived?") == res
    plain = gmail.prepend_review_header(body, confidence="HIGH", open_question="Q?", bold=False)
    assert plain == "Confidence: HIGH | Open question: Q?\n\nउत्तरम् इदम्।"
    assert gmail.prepend_review_header(body) == body


def test_markdown_to_gmail_html_renders_large_font_and_bold():
    md_body = (
        "**Confidence:** HIGH | **Open question:** कथम्?\n\n"
        "अत्र **पचाद्यच्** (`३.१.१३४`) इति ज्ञेयम्:\n\n"
        "- **प्रथमः** पक्षः\n"
        "- द्वितीयः *पक्षः*\n\n"
        "> उद्धरणम्\n"
    )
    html = gmail.markdown_to_gmail_html(md_body)
    assert "font-size: large;" in html
    assert "<strong>Confidence:</strong>" in html
    assert "<strong>पचाद्यच्</strong>" in html
    assert "<em>पक्षः</em>" in html
    assert "<ul " in html and "<blockquote " in html
    assert "**" not in html

    msg, payload = gmail.build_message_payload(
        to="shabda-shAstram@googlegroups.com",
        subject="Re: दन्धनम्",
        body=md_body,
        markdown_html=True,
    )
    assert msg.is_multipart()
    raw_bytes = base64.urlsafe_b64decode(payload["raw"].encode("ascii"))
    parsed = BytesParser(policy=policy.default).parsebytes(raw_bytes)
    parts = {part.get_content_type(): part.get_content() for part in parsed.iter_parts()}
    assert "text/plain" in parts and "text/html" in parts
    assert "font-size: large;" in parts["text/html"]
    assert "<strong>पचाद्यच्</strong>" in parts["text/html"]


def test_extract_group_addresses_excludes_bvparishat_and_deduplicates():
    msgs = [
        {
            "to": "bvparishat@googlegroups.com, shabda-shAstram@googlegroups.com",
            "cc": '"Hindu-vidyA" <hindu-vidya@googlegroups.com>',
        },
        {
            "to": "shabda-shastram@googlegroups.com, tantrollasah@googlegroups.com",
            "cc": "someone@example.com",
        },
    ]
    assert gmail.extract_group_addresses(msgs) == [
        "shabda-shAstram@googlegroups.com",
        "hindu-vidya@googlegroups.com",
        "tantrollasah@googlegroups.com",
    ]


def test_pick_reply_parent_prefers_list_msg_over_later_private_reply():
    msgs = [
        {"message_id": "<m1@mail>", "to": "shabda-shAstram@googlegroups.com", "cc": "", "list_id": ""},
        {"message_id": "<m2@mail>", "to": "private@example.com", "cc": "", "list_id": ""},
    ]
    parent, had_later = gmail.pick_reply_parent(msgs, preferred_recipient="shabda-shastram")
    assert parent["message_id"] == "<m1@mail>"
    assert had_later is True


def test_call_with_backoff_retries_rate_limit():
    attempts = []
    sleeps = []

    def flaky():
        attempts.append(1)
        if len(attempts) < 3:
            raise RuntimeError("HttpError 429 rateLimitExceeded")
        return "ok"

    assert gmail.call_with_backoff(flaky, max_retries=4, base_backoff_seconds=5.0, sleep_fn=sleeps.append) == "ok"
    assert sleeps == [5.0, 10.0]


def test_send_manifest_dry_run_and_resumable_execute(tmp_path):
    import json

    draft1 = tmp_path / "D01.txt"
    draft2 = tmp_path / "D02.txt"
    draft1.write_text("Sent by Gemini 4 Neon on behest of vishvAsa's prompt - {test}\n\nAnswer 1", encoding="utf-8")
    draft2.write_text("Sent by Gemini 4 Neon on behest of vishvAsa's prompt - {test}\n\nAnswer 2", encoding="utf-8")
    manifest = {
        "drafts": [
            {
                "id": "D01",
                "to": "shabda-shAstram@googlegroups.com",
                "other_groups": ["hindu-vidya@googlegroups.com", "bvparishat@googlegroups.com"],
                "subject": "Re: प्रश्नः १",
                "threadId": "thr-1",
                "in_reply_to": "<p1@mail>",
                "references": "<p1@mail>",
                "body_file": str(draft1),
                "rel": "2024/01/01/q1",
            },
            {
                "id": "D02",
                "to": "shabda-shAstram@googlegroups.com",
                "other_groups": [],
                "subject": "Re: प्रश्नः २",
                "threadId": "thr-2",
                "in_reply_to": "<p2@mail>",
                "references": "<p2@mail>",
                "body_file": str(draft2),
                "rel": "2024/01/02/q2",
            },
        ]
    }
    mpath = tmp_path / "send_manifest.json"
    mpath.write_text(json.dumps(manifest, ensure_ascii=False), encoding="utf-8")

    # 1. Dry-run with preserve-groups strips bvparishat
    dry = gmail.send_manifest(mpath, execute=False, recipient_mode="preserve-groups")
    assert [r["status"] for r in dry] == ["dry_run", "dry_run"]
    assert dry[0]["cc"] == "hindu-vidya@googlegroups.com"
    assert "bvparishat" not in str(dry[0]["cc"])

    # 2. Live send with fake service + resumability
    sent_payloads = []

    class FakeSendCall:
        def __init__(self, body):
            self._body = body

        def execute(self):
            sent_payloads.append(self._body)
            return {"id": f"msg-{len(sent_payloads)}", "threadId": self._body["threadId"]}

    class FakeService:
        def users(self):
            return self

        def messages(self):
            return self

        def send(self, userId, body):
            assert userId == "me"
            return FakeSendCall(body)

    sleeps = []
    log_path = tmp_path / "sent_log.json"
    res1 = gmail.send_manifest(
        mpath,
        execute=True,
        recipient_mode="preserve-groups",
        only=["D01"],
        sent_log_path=log_path,
        service=FakeService(),
        sleep_fn=sleeps.append,
    )
    assert len(res1) == 1 and res1[0]["status"] == "sent"
    assert len(sent_payloads) == 1

    # Re-run all: D01 is skipped as already_sent, only D02 is sent
    res2 = gmail.send_manifest(
        mpath,
        execute=True,
        recipient_mode="preserve-groups",
        sent_log_path=log_path,
        service=FakeService(),
        sleep_fn=sleeps.append,
    )
    assert [r["status"] for r in res2] == ["already_sent", "sent"]
    assert len(sent_payloads) == 2


def test_cli_send_manifest_dry_run_needs_no_auth(tmp_path, capsys):
    import json

    draft = tmp_path / "D01.txt"
    draft.write_text("Hello", encoding="utf-8")
    mpath = tmp_path / "m.json"
    mpath.write_text(
        json.dumps(
            {
                "drafts": [
                    {
                        "id": "D01",
                        "to": "shabda-shAstram@googlegroups.com",
                        "other_groups": ["kalpa-prayoga@googlegroups.com"],
                        "subject": "Re: test",
                        "threadId": "thr-1",
                        "in_reply_to": "<p1@mail>",
                        "references": "<p1@mail>",
                        "body_file": str(draft),
                    }
                ]
            }
        ),
        encoding="utf-8",
    )
    rc = gmail.main(["send-manifest", str(mpath), "--recipient-mode", "preserve-groups"])
    assert rc == 0
    out = capsys.readouterr().out
    assert "[DRY_RUN 1/1] D01" in out
    assert "kalpa-prayoga@googlegroups.com" in out


def test_cli_send_to_self_mark_unread_and_fallback(tmp_path, monkeypatch, capsys):
    body_file = tmp_path / "msg.md"
    body_file.write_text("Held YT comment alert.", encoding="utf-8")

    class FakeService:
        def __init__(self):
            self.sent_bodies = []

        def users(self):
            return self

        def getProfile(self, userId="me"):
            return type("_C", (), {"execute": lambda _s: {"emailAddress": "self@example.com"}})()

        def messages(self):
            return self

        def send(self, userId="me", body=None):
            self.sent_bodies.append(dict(body or {}))
            if "labelIds" in (body or {}):
                return type("_C", (), {"execute": lambda _s: (_ for _ in ()).throw(RuntimeError("labelIds rejected"))})()
            return type("_C", (), {"execute": lambda _s: {"id": "m-1", "threadId": "t-1"}})()

        def get(self, userId="me", id="", format="minimal"):
            return type("_C", (), {"execute": lambda _s: {"id": id, "labelIds": ["UNREAD", "INBOX"]}})()

    fake = FakeService()
    monkeypatch.setattr(gmail, "build_service", lambda **kwargs: fake)

    rc_dry = gmail.main(["send", "--to", "self", "--subject", "YT", "--body-file", str(body_file), "--mark-unread", "--dry-run"])
    assert rc_dry == 0
    assert "To: self@example.com" in capsys.readouterr().out

    rc_live = gmail.main(["send", "--to", "self", "--subject", "YT", "--body-file", str(body_file), "--mark-unread"])
    assert rc_live == 0
    assert len(fake.sent_bodies) == 2
    assert fake.sent_bodies[0].get("labelIds") == ["UNREAD"]
    assert "labelIds" not in fake.sent_bodies[1]
    assert "UNREAD=True" in capsys.readouterr().out


def test_get_thread_messages_include_body_flag():
    calls = []

    class FakeCore:
        def get_thread_messages(self, thread_id, user_id="me"):
            calls.append(("meta", thread_id, user_id))
            return [{"id": "m1", "subject": "hi"}]

        def get_thread_messages_full(self, thread_id, user_id="me"):
            calls.append(("full", thread_id, user_id))
            return [{"id": "m1", "subject": "hi", "body": "नमस्ते", "body_format": "plain"}]

    svc = gmail._RustGmailService(FakeCore())
    meta = gmail.get_thread_messages(svc, "t1")
    full = gmail.get_thread_messages(svc, "t1", include_body=True)
    assert calls == [("meta", "t1", "me"), ("full", "t1", "me")]
    assert "body" not in meta[0]
    assert full[0]["body"] == "नमस्ते"
    assert full[0]["body_format"] == "plain"


def test_mark_as_read_and_cli(monkeypatch, capsys):
    batch_calls = []

    class FakeCore:
        def list_messages(self, query, max_results=5, user_id="me"):
            assert query == "is:unread label:ci"
            assert max_results == 10
            return [
                {"id": "m1", "date": "2026-12-30", "subject": "CI failed 1"},
                {"id": "m2", "date": "2026-12-30", "subject": "CI failed 2"},
            ]

        def batch_modify_messages(self, msg_ids, add_label_ids=None, remove_label_ids=None, user_id="me"):
            batch_calls.append((list(msg_ids), list(add_label_ids or []), list(remove_label_ids or []), user_id))
            return len(msg_ids)

    svc = gmail._RustGmailService(FakeCore())
    monkeypatch.setattr(gmail, "build_service", lambda **kwargs: svc)

    rc_dry = gmail.main(["mark-read", "--q", "is:unread label:ci", "--limit", "10", "--id", "m3", "--dry-run"])
    assert rc_dry == 0
    out_dry = capsys.readouterr().out
    assert "would mark 3 message(s) as read" in out_dry
    assert "CI failed 1" in out_dry
    assert "- id=m3" in out_dry
    assert batch_calls == []

    rc_live = gmail.main(["mark-read", "--q", "is:unread label:ci", "--limit", "10", "--id", "m2", "--id", "m3"])
    assert rc_live == 0
    assert "Marked 3 message(s) as read." in capsys.readouterr().out
    assert batch_calls == [(["m1", "m2", "m3"], [], ["UNREAD"], "me")]


def test_clear_fixed_ci_cli(monkeypatch, capsys):
    import json

    calls = []

    class FakeCore:
        def clear_fixed_ci_emails(self, limit=50, dry_run=False, user_id="me"):
            calls.append((limit, dry_run, user_id))
            return {"unread": 1, "dry_run": dry_run, "would_mark_read": 1, "marked_read": 0 if dry_run else 1}

    svc = gmail._RustGmailService(FakeCore())
    monkeypatch.setattr(gmail, "build_service", lambda **kwargs: svc)

    rc = gmail.main(["clear-fixed-ci", "--limit", "25", "--dry-run"])
    assert rc == 0
    out = json.loads(capsys.readouterr().out)
    assert out["dry_run"] is True and out["would_mark_read"] == 1
    assert calls == [(25, True, "me")]

