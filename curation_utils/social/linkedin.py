"""LinkedIn OAuth 2.0 + Posts API helper (`/rest/posts`)."""

from __future__ import annotations

import argparse
import secrets
import time
from typing import Any, Mapping, Sequence

import requests

from curation_utils.social._oauth import (
    build_authorize_url,
    default_social_token_file,
    extract_code_from_input,
    load_json_cache,
    load_toml_section,
    read_text_with_attribution,
    run_localhost_oauth_callback,
    save_json_cache,
)

AUTHORIZE_URL = "https://www.linkedin.com/oauth/v2/authorization"
TOKEN_URL = "https://www.linkedin.com/oauth/v2/accessToken"
USERINFO_URL = "https://api.linkedin.com/v2/userinfo"
POSTS_URL = "https://api.linkedin.com/rest/posts"
DEFAULT_REDIRECT_URI = "http://localhost:18765/callback"
DEFAULT_SCOPES = ("openid", "profile", "w_member_social")
DEFAULT_API_VERSION = "202610"


def default_token_file() -> str:
    """Resolve the cached LinkedIn OAuth token JSON path."""
    return default_social_token_file("linkedin_tokens.json")


def resolve_app_credentials(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, str, str]:
    """Resolve `(client_id, client_secret, redirect_uri)` from args or `tokens.toml` `[linkedin]`."""
    section = load_toml_section("linkedin", tokens_toml=tokens_toml)
    resolved_id = (client_id or section.get("client_id") or "").strip()
    # Allow `linkedin.gen` as shorthand for client_secret when `client_secret` isn't explicit.
    resolved_secret = (client_secret or section.get("client_secret") or section.get("gen") or "").strip()
    resolved_redirect = (
        redirect_uri or section.get("redirect_uri") or DEFAULT_REDIRECT_URI
    ).strip()
    if not resolved_id or not resolved_secret:
        raise RuntimeError(
            "LinkedIn OAuth requires both `client_id` and `client_secret` (e.g. under `[linkedin]` "
            "in tokens.toml). Currently missing: "
            + ", ".join(name for name, val in (("client_id", resolved_id), ("client_secret", resolved_secret)) if not val)
        )
    return resolved_id, resolved_secret, resolved_redirect


def exchange_code(
    code_or_url: str,
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Exchange a LinkedIn authorization code (or pasted redirect URL) for a token cache."""
    cid, csec, redir = resolve_app_credentials(
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        tokens_toml=tokens_toml,
    )
    code = extract_code_from_input(code_or_url)
    token_resp = requests.post(
        TOKEN_URL,
        data={
            "grant_type": "authorization_code",
            "code": code,
            "client_id": cid,
            "client_secret": csec,
            "redirect_uri": redir,
        },
        timeout=20,
    )
    token_resp.raise_for_status()
    tok_data = token_resp.json()
    access_token = tok_data["access_token"]

    profile = fetch_userinfo(access_token)
    expires_in = int(tok_data.get("expires_in") or 5184000)
    cached = {
        "access_token": access_token,
        "expires_at": int(time.time()) + expires_in,
        "refresh_token": tok_data.get("refresh_token", ""),
        "scope": tok_data.get("scope", " ".join(scopes)),
        "sub": profile.get("sub", ""),
        "name": profile.get("name", ""),
        "author_urn": f"urn:li:person:{profile['sub']}" if profile.get("sub") else "",
    }
    save_json_cache(token_file or default_token_file(), cached)
    return cached


def authorize_interactively(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    """Run 3-legged LinkedIn OAuth, fetch member URN, and persist token cache."""
    cid, csec, redir = resolve_app_credentials(
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        tokens_toml=tokens_toml,
    )
    state = secrets.token_urlsafe(24)
    url = build_authorize_url(
        AUTHORIZE_URL,
        {
            "response_type": "code",
            "client_id": cid,
            "redirect_uri": redir,
            "state": state,
            "scope": " ".join(scopes),
        },
    )
    code = run_localhost_oauth_callback(url, redir, expected_state=state, timeout_seconds=timeout_seconds)
    return exchange_code(
        code_or_url=code,
        client_id=cid,
        client_secret=csec,
        redirect_uri=redir,
        scopes=scopes,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def load_access_token(
    token_file: str | None = None,
    tokens_toml: str | None = None,
    interactive: bool = False,
) -> tuple[str, str]:
    """Return `(access_token, author_urn)` from `[linkedin].access_token` or cached OAuth JSON."""
    section = load_toml_section("linkedin", tokens_toml=tokens_toml)
    direct = (section.get("access_token") or "").strip()
    if direct:
        sub = (section.get("person_id") or section.get("sub") or "").strip()
        if not sub:
            profile = fetch_userinfo(direct)
            sub = profile["sub"]
        return direct, f"urn:li:person:{sub}"

    cached = load_json_cache(token_file or default_token_file())
    if cached and cached.get("access_token"):
        expires_at = int(cached.get("expires_at") or 0)
        if expires_at == 0 or expires_at > int(time.time()) + 60:
            author_urn = cached.get("author_urn") or ""
            if not author_urn:
                profile = fetch_userinfo(cached["access_token"])
                author_urn = f"urn:li:person:{profile['sub']}"
            return str(cached["access_token"]), str(author_urn)

    if not interactive:
        raise RuntimeError(
            "No valid LinkedIn access token cached. Run `python -m curation_utils.social.linkedin auth` first."
        )
    refreshed = authorize_interactively(token_file=token_file, tokens_toml=tokens_toml)
    return str(refreshed["access_token"]), str(refreshed["author_urn"])


def fetch_userinfo(access_token: str) -> dict[str, Any]:
    """Fetch OpenID member profile (`sub`, `name`) for the authenticated LinkedIn user."""
    resp = requests.get(
        USERINFO_URL,
        headers={"Authorization": f"Bearer {access_token}"},
        timeout=15,
    )
    resp.raise_for_status()
    return resp.json()


def build_post_request(
    author_urn: str,
    commentary: str,
    visibility: str = "PUBLIC",
    api_version: str = DEFAULT_API_VERSION,
) -> tuple[dict[str, str], dict[str, Any]]:
    """Build `(headers, body)` for LinkedIn `POST /rest/posts`."""
    if not author_urn or not author_urn.startswith("urn:li:"):
        raise ValueError(f"Expected a LinkedIn URN like urn:li:person:<id>, got: {author_urn!r}")
    if not commentary or not commentary.strip():
        raise ValueError("LinkedIn post commentary must be non-empty.")

    headers = {
        "X-Restli-Protocol-Version": "2.0.0",
        "Linkedin-Version": api_version,
        "Content-Type": "application/json",
    }
    body: dict[str, Any] = {
        "author": author_urn,
        "commentary": commentary,
        "visibility": visibility,
        "distribution": {
            "feedDistribution": "MAIN_FEED",
            "targetEntities": [],
            "thirdPartyDistributionChannels": [],
        },
        "lifecycleState": "PUBLISHED",
    }
    return headers, body


def publish_post(
    access_token: str,
    author_urn: str,
    commentary: str,
    visibility: str = "PUBLIC",
    api_version: str = DEFAULT_API_VERSION,
) -> Mapping[str, Any]:
    """Publish a text/link post on LinkedIn and return the created post URN/status."""
    headers, body = build_post_request(
        author_urn=author_urn,
        commentary=commentary,
        visibility=visibility,
        api_version=api_version,
    )
    headers["Authorization"] = f"Bearer {access_token}"
    resp = requests.post(POSTS_URL, headers=headers, json=body, timeout=20)
    resp.raise_for_status()
    return {
        "status_code": resp.status_code,
        "post_id": resp.headers.get("x-restli-id", ""),
    }


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="LinkedIn OAuth 2.0 + Posts API CLI")
    parser.add_argument("--tokens-toml", default=None, help="Path to tokens.toml")
    parser.add_argument("--token-file", default=None, help="Path to LinkedIn OAuth JSON cache")
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth", help="Authorize LinkedIn OAuth 2.0 and cache access token")
    auth_p.add_argument("--client-id", default=None, help="LinkedIn App Client ID")
    auth_p.add_argument("--client-secret", default=None, help="LinkedIn App Client Secret")
    auth_p.add_argument("--redirect-uri", default=None, help="Authorized localhost redirect URI")

    exch_p = sub.add_parser("exchange", help="Exchange pasted redirect URL or auth code for token")
    exch_p.add_argument("--code", required=True, help="OAuth code or full callback URL")
    exch_p.add_argument("--client-id", default=None)
    exch_p.add_argument("--client-secret", default=None)
    exch_p.add_argument("--redirect-uri", default=None)

    sub.add_parser("whoami", help="Verify cached LinkedIn access token via /v2/userinfo")

    post_p = sub.add_parser("post", help="Publish a LinkedIn post (or --dry-run preview)")
    post_p.add_argument("--body-file", required=True, help="UTF-8 post file or '-' for stdin")
    post_p.add_argument("--visibility", default="PUBLIC", choices=("PUBLIC", "CONNECTIONS"))
    post_p.add_argument("--llm-name", default=None, help="Prepend agent attribution with LLM name")
    post_p.add_argument("--prompt", default=None, help="User prompt summary for agent attribution")
    post_p.add_argument("--dry-run", action="store_true", help="Preview payload without posting")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "auth":
        cached = authorize_interactively(
            client_id=args.client_id,
            client_secret=args.client_secret,
            redirect_uri=args.redirect_uri,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Authenticated LinkedIn user: {cached.get('name')} ({cached.get('author_urn')})")
        return 0

    if args.command == "exchange":
        cached = exchange_code(
            code_or_url=args.code,
            client_id=args.client_id,
            client_secret=args.client_secret,
            redirect_uri=args.redirect_uri,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Authenticated LinkedIn user: {cached.get('name')} ({cached.get('author_urn')})")
        return 0

    if args.command == "whoami":
        token, urn = load_access_token(token_file=args.token_file, tokens_toml=args.tokens_toml)
        profile = fetch_userinfo(token)
        print(f"LinkedIn account: {profile.get('name')} ({urn})")
        return 0

    if args.command == "post":
        text = read_text_with_attribution(args.body_file, args.llm_name, args.prompt)
        if args.dry_run:
            headers, body = build_post_request("urn:li:person:<dry-run>", text, visibility=args.visibility)
            print("=== DRY RUN (not posted) ===")
            print("Headers:", headers)
            print("Body:\n" + body["commentary"])
            return 0
        token, urn = load_access_token(token_file=args.token_file, tokens_toml=args.tokens_toml)
        res = publish_post(token, urn, text, visibility=args.visibility)
        print(f"Published LinkedIn post status={res['status_code']} id={res['post_id']}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
