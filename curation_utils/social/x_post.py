"""X (x.com / Twitter API v2) OAuth 2.0 PKCE & OAuth 1.0a posting helper."""

from __future__ import annotations

import argparse
import secrets
import time
from typing import Any, Mapping, Sequence

import requests

from curation_utils.social._oauth import (
    build_authorize_url,
    default_social_token_file,
    generate_pkce_pair,
    load_json_cache,
    load_toml_section,
    read_text_with_attribution,
    run_localhost_oauth_callback,
    save_json_cache,
)

AUTHORIZE_URL = "https://x.com/i/oauth2/authorize"
TOKEN_URL = "https://api.x.com/2/oauth2/token"
USERS_ME_URL = "https://api.x.com/2/users/me"
TWEETS_URL = "https://api.x.com/2/tweets"
DEFAULT_REDIRECT_URI = "http://localhost:18766/callback"
DEFAULT_SCOPES = ("tweet.read", "tweet.write", "users.read", "offline.access")


def default_token_file() -> str:
    """Resolve cached X OAuth 2.0 user token JSON path."""
    return default_social_token_file("x_tokens.json")


def authorize_pkce(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    """Run X OAuth 2.0 Authorization Code + PKCE flow and cache user + refresh tokens."""
    section = load_toml_section("x", tokens_toml=tokens_toml)
    cid = (client_id or section.get("client_id") or "").strip()
    csec = (client_secret or section.get("client_secret") or "").strip()
    redir = (redirect_uri or section.get("redirect_uri") or DEFAULT_REDIRECT_URI).strip()
    if not cid:
        raise RuntimeError(
            "X OAuth 2.0 requires `client_id` under `[x]` in tokens.toml (or `--client-id`)."
        )

    verifier, challenge = generate_pkce_pair()
    state = secrets.token_urlsafe(24)
    url = build_authorize_url(
        AUTHORIZE_URL,
        {
            "response_type": "code",
            "client_id": cid,
            "redirect_uri": redir,
            "scope": " ".join(scopes),
            "state": state,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
        },
    )
    code = run_localhost_oauth_callback(url, redir, expected_state=state, timeout_seconds=timeout_seconds)

    data = {
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": redir,
        "client_id": cid,
        "code_verifier": verifier,
    }
    auth = (cid, csec) if csec else None
    resp = requests.post(TOKEN_URL, data=data, auth=auth, timeout=20)
    resp.raise_for_status()
    tok = resp.json()
    tok["client_id"] = cid
    tok["expires_at"] = int(time.time()) + int(tok.get("expires_in") or 7200)
    save_json_cache(token_file or default_token_file(), tok)
    return tok


def refresh_pkce_token(
    cached: Mapping[str, Any],
    client_secret: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Refresh an expired X OAuth 2.0 user access token using its `refresh_token`."""
    section = load_toml_section("x", tokens_toml=tokens_toml)
    cid = str(cached.get("client_id") or section.get("client_id") or "").strip()
    csec = (client_secret or section.get("client_secret") or "").strip()
    refresh_tok = str(cached.get("refresh_token") or "").strip()
    if not cid or not refresh_tok:
        raise RuntimeError("Cannot refresh X OAuth 2.0 token without client_id and refresh_token.")

    resp = requests.post(
        TOKEN_URL,
        data={
            "grant_type": "refresh_token",
            "refresh_token": refresh_tok,
            "client_id": cid,
        },
        auth=(cid, csec) if csec else None,
        timeout=20,
    )
    resp.raise_for_status()
    tok = resp.json()
    tok["client_id"] = cid
    tok["expires_at"] = int(time.time()) + int(tok.get("expires_in") or 7200)
    save_json_cache(token_file or default_token_file(), tok)
    return tok


def _extract_oauth1_creds(source: Mapping[str, Any] | None) -> dict[str, str] | None:
    if not isinstance(source, Mapping):
        return None
    nested = source.get("gen") if isinstance(source.get("gen"), Mapping) else None
    merged = {**source, **(nested or {})}
    ck = str(merged.get("consumer_api_key") or merged.get("consumer_key") or merged.get("api_key") or "").strip()
    cs = str(
        merged.get("consumer_api_secret_key")
        or merged.get("consumer_secret")
        or merged.get("api_key_sec")
        or merged.get("api_secret")
        or ""
    ).strip()
    at = str(merged.get("access_token") or "").strip()
    ats = str(merged.get("access_token_secret") or merged.get("access_token_sec") or "").strip()
    if ck and cs and at and ats:
        return {
            "consumer_api_key": ck,
            "consumer_api_secret_key": cs,
            "access_token": at,
            "access_token_secret": ats,
        }
    return None


def build_session(
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, Any]:
    """Return `('oauth2', bearer_token)` or `('oauth1', OAuth1Session)` from cached creds."""
    section = load_toml_section("x", tokens_toml=tokens_toml)
    if not oauth1_json:
        cached = load_json_cache(token_file or default_token_file())
        if cached and cached.get("access_token"):
            expires_at = int(cached.get("expires_at") or 0)
            if expires_at and expires_at <= int(time.time()) + 60 and cached.get("refresh_token"):
                cached = refresh_pkce_token(
                    cached, token_file=token_file, tokens_toml=tokens_toml
                )
            return "oauth2", str(cached["access_token"])

    oauth1_creds = _extract_oauth1_creds(load_json_cache(oauth1_json) if oauth1_json else section)
    if oauth1_creds:
        from requests_oauthlib import OAuth1Session
        session = OAuth1Session(
            oauth1_creds["consumer_api_key"],
            client_secret=oauth1_creds["consumer_api_secret_key"],
            resource_owner_key=oauth1_creds["access_token"],
            resource_owner_secret=oauth1_creds["access_token_secret"],
        )
        return "oauth1", session

    raise RuntimeError(
        "No valid X user-context credentials found. App-only Bearer tokens cannot post to X; "
        "configure `[x].client_id` (OAuth 2.0 PKCE) or add OAuth 1.0a `access_token` + "
        "`access_token_secret` alongside `api_key`/`api_key_sec` under `[x.gen]` in tokens.toml."
    )


def build_post_payload(text: str, reply_to_id: str | None = None) -> dict[str, Any]:
    """Validate and construct the `POST /2/tweets` JSON payload."""
    cleaned = (text or "").strip()
    if not cleaned:
        raise ValueError("X post text must be non-empty.")
    payload: dict[str, Any] = {"text": cleaned}
    if reply_to_id:
        payload["reply"] = {"in_reply_to_tweet_id": str(reply_to_id).strip()}
    return payload


def whoami(
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Verify the authenticated X account via `GET /2/users/me`."""
    kind, cred = build_session(
        oauth1_json=oauth1_json, token_file=token_file, tokens_toml=tokens_toml
    )
    if kind == "oauth2":
        resp = requests.get(
            USERS_ME_URL, headers={"Authorization": f"Bearer {cred}"}, timeout=15
        )
    else:
        resp = cred.get(USERS_ME_URL, timeout=15)
    resp.raise_for_status()
    return resp.json()


def publish_post(
    text: str,
    reply_to_id: str | None = None,
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Create a post on X using `POST /2/tweets`."""
    payload = build_post_payload(text=text, reply_to_id=reply_to_id)
    kind, cred = build_session(
        oauth1_json=oauth1_json, token_file=token_file, tokens_toml=tokens_toml
    )
    if kind == "oauth2":
        resp = requests.post(
            TWEETS_URL,
            headers={"Authorization": f"Bearer {cred}", "Content-Type": "application/json"},
            json=payload,
            timeout=20,
        )
    else:
        resp = cred.post(TWEETS_URL, json=payload, timeout=20)
    resp.raise_for_status()
    return resp.json()


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="X (x.com) API v2 OAuth & posting CLI")
    parser.add_argument("--tokens-toml", default=None, help="Path to tokens.toml")
    parser.add_argument("--token-file", default=None, help="Path to X OAuth 2.0 JSON cache")
    parser.add_argument("--oauth1-json", default=None, help="Optional OAuth 1.0a credential JSON")
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth", help="Authorize X OAuth 2.0 PKCE and cache user token")
    auth_p.add_argument("--client-id", default=None, help="X App OAuth 2.0 Client ID")
    auth_p.add_argument("--client-secret", default=None, help="Optional X OAuth 2.0 Client Secret")
    auth_p.add_argument("--redirect-uri", default=None, help="Authorized localhost callback URI")

    sub.add_parser("whoami", help="Verify X credentials via GET /2/users/me")

    post_p = sub.add_parser("post", help="Publish a post on X (or --dry-run preview)")
    post_p.add_argument("--body-file", required=True, help="UTF-8 post file or '-' for stdin")
    post_p.add_argument("--reply-to", default=None, help="Optional parent post ID to reply to")
    post_p.add_argument("--llm-name", default=None, help="Prepend agent attribution with LLM name")
    post_p.add_argument("--prompt", default=None, help="User prompt summary for agent attribution")
    post_p.add_argument("--dry-run", action="store_true", help="Preview payload without posting")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "auth":
        authorize_pkce(
            client_id=args.client_id,
            client_secret=args.client_secret,
            redirect_uri=args.redirect_uri,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        info = whoami(token_file=args.token_file, tokens_toml=args.tokens_toml)
        data = info.get("data", {})
        print(f"Authenticated X account: @{data.get('username')} (id={data.get('id')})")
        return 0

    if args.command == "whoami":
        info = whoami(
            oauth1_json=args.oauth1_json, token_file=args.token_file, tokens_toml=args.tokens_toml
        )
        data = info.get("data", {})
        print(f"X account: @{data.get('username')} (id={data.get('id')})")
        return 0

    if args.command == "post":
        text = read_text_with_attribution(args.body_file, args.llm_name, args.prompt)
        payload = build_post_payload(text=text, reply_to_id=args.reply_to)
        if args.dry_run:
            print("=== DRY RUN (not posted) ===")
            print(payload["text"])
            return 0
        res = publish_post(
            text=text,
            reply_to_id=args.reply_to,
            oauth1_json=args.oauth1_json,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Published X post id={res.get('data', {}).get('id')}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
