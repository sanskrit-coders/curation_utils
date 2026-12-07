"""Shared OAuth 2.0 localhost callback, PKCE, and token-cache helpers for social modules."""

from __future__ import annotations

import base64
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import secrets
import sys
import threading
import tomllib
from typing import Any, Mapping
from urllib.parse import parse_qs, urlencode, urlparse
import webbrowser

from curation_utils.google.gmail import prepend_agent_attribution

DEFAULT_TOKENS_TOML = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/tokens.toml"
)
DEFAULT_SOCIAL_DIR = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/social"
)


def default_tokens_toml() -> str:
    """Return path to `tokens.toml` (honoring `KUNCHIKA_TOKENS_TOML` override)."""
    return os.path.expanduser(
        os.environ.get("KUNCHIKA_TOKENS_TOML", "").strip() or DEFAULT_TOKENS_TOML
    )


def _extract_toml_section_text(raw: str, section: str) -> str:
    """Slice lines belonging to `[section]` (and `[section.*]`) out of raw TOML text."""
    lines: list[str] = []
    in_section = False
    prefix = f"{section}."
    for line in raw.splitlines(keepends=True):
        stripped = line.strip()
        if stripped.startswith("[") and not stripped.startswith("[["):
            header = stripped[1:].split("]", 1)[0].strip()
            in_section = header == section or header.startswith(prefix)
        if in_section:
            lines.append(line)
    return "".join(lines)


def load_toml_section(section: str, tokens_toml: str | None = None) -> dict[str, Any]:
    """Read a table from `tokens.toml`, returning `{}` if the file or section is absent."""
    toml_path = os.path.expanduser(tokens_toml or default_tokens_toml())
    if not os.path.exists(toml_path):
        return {}
    raw = Path(toml_path).read_text(encoding="utf-8")
    try:
        data = tomllib.loads(raw)
    except tomllib.TOMLDecodeError:
        snippet = _extract_toml_section_text(raw, section)
        if not snippet:
            return {}
        data = tomllib.loads(snippet)
    val = data.get(section)
    return dict(val) if isinstance(val, Mapping) else {}


def default_social_token_file(filename: str, social_dir: str | None = None) -> str:
    """Resolve the per-platform token JSON cache path under `kunchikA/social/`."""
    base = os.path.expanduser(social_dir or DEFAULT_SOCIAL_DIR)
    return os.path.join(base, filename)


def load_json_cache(token_file: str) -> dict[str, Any] | None:
    """Load cached JSON credentials from `token_file`, or return `None` if absent."""
    expanded = os.path.expanduser(token_file)
    if not os.path.exists(expanded):
        return None
    with open(expanded, encoding="utf-8") as handle:
        data = json.load(handle)
    return dict(data) if isinstance(data, Mapping) else None


def save_json_cache(token_file: str, payload: Mapping[str, Any]) -> str:
    """Write credential JSON to `token_file` with restrictive `0o600` permissions."""
    target = Path(os.path.expanduser(token_file))
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    try:
        os.chmod(target, 0o600)
    except OSError:
        pass
    return str(target)


def generate_pkce_pair() -> tuple[str, str]:
    """Generate `(code_verifier, S256_code_challenge)` for OAuth 2.0 PKCE."""
    verifier = secrets.token_urlsafe(64)
    digest = hashlib.sha256(verifier.encode("ascii")).digest()
    challenge = base64.urlsafe_b64encode(digest).rstrip(b"=").decode("ascii")
    return verifier, challenge


def build_authorize_url(auth_endpoint: str, params: Mapping[str, str]) -> str:
    """Construct an OAuth authorization URL cleanly encoding query parameters."""
    filtered = {k: v for k, v in params.items() if v is not None and v != ""}
    return f"{auth_endpoint}?{urlencode(filtered)}"


def run_localhost_oauth_callback(
    authorize_url: str,
    redirect_uri: str,
    expected_state: str,
    timeout_seconds: int = 180,
    open_browser: bool = True,
) -> str:
    """Listen on `redirect_uri`'s localhost port and return the OAuth authorization `code`."""
    parsed = urlparse(redirect_uri)
    host = parsed.hostname or "localhost"
    port = parsed.port or (443 if parsed.scheme == "https" else 80)
    expected_path = parsed.path or "/"

    captured: dict[str, str | None] = {"code": None, "error": None}
    done = threading.Event()

    class _CallbackHandler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:  # noqa: N802 (BaseHTTPRequestHandler hook)
            req = urlparse(self.path)
            if req.path != expected_path:
                self.send_response(404)
                self.end_headers()
                return
            query = parse_qs(req.query)
            state = (query.get("state") or [""])[0]
            if query.get("error"):
                captured["error"] = (query.get("error_description") or query["error"])[0]
                self._respond(400, f"OAuth authorization error: {captured['error']}")
                done.set()
                return
            if state != expected_state:
                captured["error"] = "CSRF state mismatch in OAuth callback."
                self._respond(400, captured["error"])
                done.set()
                return
            code = (query.get("code") or [""])[0]
            if not code:
                captured["error"] = "Missing authorization code in OAuth callback."
                self._respond(400, captured["error"])
                done.set()
                return
            captured["code"] = code
            self._respond(200, "Authorization completed. You may close this browser tab.")
            done.set()

        def log_message(self, format: str, *args: object) -> None:
            return

        def _respond(self, status: int, body: str) -> None:
            data = body.encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = _ReusableHTTPServer((host, port), _CallbackHandler)
    server.timeout = 0.5
    thread = threading.Thread(target=_serve_until_event, args=(server, done), daemon=True)
    thread.start()

    try:
        print(f"Authorize in browser: {authorize_url}", flush=True)
        if open_browser:
            webbrowser.open(authorize_url)
        if not done.wait(timeout=timeout_seconds):
            raise TimeoutError(
                f"Timed out after {timeout_seconds}s waiting for OAuth callback on {redirect_uri}."
            )
    finally:
        done.set()
        thread.join(timeout=2)
        server.server_close()

    if captured["error"]:
        raise RuntimeError(captured["error"])
    if not captured["code"]:
        raise RuntimeError("OAuth callback completed without an authorization code.")
    return captured["code"]


class _ReusableHTTPServer(HTTPServer):
    allow_reuse_address = True


def extract_code_from_input(code_or_url: str, expected_state: str | None = None) -> str:
    """Extract an OAuth authorization `code` from either a raw code or redirected URL."""
    cleaned = (code_or_url or "").strip()
    if not cleaned:
        raise ValueError("Missing OAuth authorization code or redirect URL.")
    if "://" in cleaned or "?" in cleaned:
        parsed = urlparse(cleaned)
        query = parse_qs(parsed.query)
        if query.get("error"):
            err = (query.get("error_description") or query["error"])[0]
            raise RuntimeError(f"OAuth authorization error: {err}")
        if expected_state is not None:
            got_state = (query.get("state") or [""])[0]
            if got_state != expected_state:
                raise RuntimeError("CSRF state mismatch in OAuth redirect URL.")
        code = (query.get("code") or [""])[0]
        if not code:
            raise ValueError("No `code` parameter found in redirect URL.")
        return code
    return cleaned


def _serve_until_event(server: HTTPServer, done: threading.Event) -> None:
    while not done.is_set():
        server.handle_request()


def read_text_with_attribution(
    body_file: str,
    llm_name: str | None = None,
    prompt: str | None = None,
) -> str:
    """Read UTF-8 body text from `body_file` (or `-` stdin) and optionally prepend attribution."""
    raw = sys.stdin.read() if body_file == "-" else Path(body_file).read_text(encoding="utf-8")
    if llm_name or prompt:
        return prepend_agent_attribution(raw, llm_name or "", prompt or "")
    return raw
