"""Instagram API with Instagram Login OAuth + container publishing helper."""

from __future__ import annotations

import argparse
import secrets
import time
from typing import Any, Mapping, Sequence

import requests

from curation_utils.social._oauth import (
    build_authorize_url,
    default_social_token_file,
    load_json_cache,
    load_toml_section,
    read_text_with_attribution,
    run_localhost_oauth_callback,
    save_json_cache,
)

AUTHORIZE_URL = "https://www.instagram.com/oauth/authorize"
SHORT_TOKEN_URL = "https://api.instagram.com/oauth/access_token"
GRAPH_BASE = "https://graph.instagram.com/v21.0"
EXCHANGE_URL = "https://graph.instagram.com/access_token"
REFRESH_URL = "https://graph.instagram.com/refresh_access_token"
DEFAULT_REDIRECT_URI = "https://localhost:18767/callback/"
DEFAULT_SCOPES = ("instagram_business_basic", "instagram_business_content_publish")


def default_token_file() -> str:
    """Resolve cached Instagram OAuth token JSON path."""
    return default_social_token_file("instagram_tokens.json")


def authorize_with_code(
    code: str,
    app_id: str | None = None,
    app_secret: str | None = None,
    redirect_uri: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    """Exchange an Instagram OAuth authorization `code` for a 60-day long-lived token."""
    section = load_toml_section("instagram", tokens_toml=tokens_toml)
    aid = (app_id or section.get("app_id") or "").strip()
    asec = (app_secret or section.get("app_secret") or "").strip()
    redir = (redirect_uri or section.get("redirect_uri") or DEFAULT_REDIRECT_URI).strip()
    if not aid or not asec:
        raise RuntimeError(
            "Instagram OAuth requires `app_id` and `app_secret` under `[instagram]` in tokens.toml."
        )

    short_resp = requests.post(
        SHORT_TOKEN_URL,
        data={
            "client_id": aid,
            "client_secret": asec,
            "grant_type": "authorization_code",
            "redirect_uri": redir,
            "code": code.strip(),
        },
        timeout=20,
    )
    short_resp.raise_for_status()
    short_data = short_resp.json()
    short_token = short_data["access_token"]

    long_resp = requests.get(
        EXCHANGE_URL,
        params={
            "grant_type": "ig_exchange_token",
            "client_secret": asec,
            "access_token": short_token,
        },
        timeout=20,
    )
    long_resp.raise_for_status()
    long_data = long_resp.json()
    access_token = long_data["access_token"]
    expires_in = int(long_data.get("expires_in") or 5184000)

    me = fetch_me(access_token)
    cached = {
        "access_token": access_token,
        "expires_at": int(time.time()) + expires_in,
        "ig_user_id": str(me.get("id") or short_data.get("user_id") or ""),
        "username": str(me.get("username") or ""),
    }
    save_json_cache(token_file or default_token_file(), cached)
    return cached


def authorize_interactively(
    app_id: str | None = None,
    app_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    """Run Instagram Login OAuth (on HTTP localhost) or print URL for manual code entry."""
    section = load_toml_section("instagram", tokens_toml=tokens_toml)
    aid = (app_id or section.get("app_id") or "").strip()
    asec = (app_secret or section.get("app_secret") or "").strip()
    redir = (redirect_uri or section.get("redirect_uri") or DEFAULT_REDIRECT_URI).strip()
    if not aid or not asec:
        raise RuntimeError(
            "Instagram OAuth requires `app_id` and `app_secret` under `[instagram]` in tokens.toml."
        )

    state = secrets.token_urlsafe(24)
    url = build_authorize_url(
        AUTHORIZE_URL,
        {
            "enable_fb_login": "0",
            "force_authentication": "1",
            "client_id": aid,
            "redirect_uri": redir,
            "response_type": "code",
            "scope": ",".join(scopes),
            "state": state,
        },
    )
    if redir.startswith("http://"):
        code = run_localhost_oauth_callback(
            url, redir, expected_state=state, timeout_seconds=timeout_seconds
        )
    else:
        raise RuntimeError(
            "Meta requires HTTPS redirect URLs (or pass --redirect-uri http://localhost:... if allowed). "
            f"Open this URL in browser, copy the `code` query param after redirect, and run "
            f"`python -m curation_utils.social.instagram exchange --code <CODE>`:\n{url}"
        )
    return authorize_with_code(
        code=code,
        app_id=aid,
        app_secret=asec,
        redirect_uri=redir,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def load_access_token(
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, str]:
    """Return `(access_token, ig_user_id)` from `[instagram]` or cached token file."""
    section = load_toml_section("instagram", tokens_toml=tokens_toml)
    direct = (section.get("access_token") or "").strip()
    if direct:
        uid = str(section.get("user_id") or "").strip()
        if not uid:
            uid = str(fetch_me(direct)["id"])
        return direct, uid

    cached = load_json_cache(token_file or default_token_file())
    if cached and cached.get("access_token"):
        access_token = str(cached["access_token"])
        expires_at = int(cached.get("expires_at") or 0)
        # Refresh long-lived Instagram token automatically if within 7 days of expiry.
        if expires_at and expires_at < int(time.time()) + 7 * 86400:
            refreshed = requests.get(
                REFRESH_URL,
                params={"grant_type": "ig_refresh_token", "access_token": access_token},
                timeout=20,
            )
            if refreshed.ok:
                rdata = refreshed.json()
                access_token = str(rdata["access_token"])
                cached["access_token"] = access_token
                cached["expires_at"] = int(time.time()) + int(rdata.get("expires_in") or 5184000)
                save_json_cache(token_file or default_token_file(), cached)
        uid = str(cached.get("ig_user_id") or fetch_me(access_token)["id"])
        return access_token, uid

    raise RuntimeError(
        "No valid Instagram access token configured. Add `app_id`/`app_secret` or `access_token` "
        "under `[instagram]` in tokens.toml."
    )


def fetch_me(access_token: str) -> dict[str, Any]:
    """Fetch authenticated Instagram Business/Creator profile metadata."""
    resp = requests.get(
        f"{GRAPH_BASE}/me",
        params={"fields": "id,username", "access_token": access_token},
        timeout=15,
    )
    resp.raise_for_status()
    return resp.json()


def validate_media_params(image_url: str | None, caption: str) -> dict[str, str]:
    """Validate and build parameters for Instagram container creation (`POST /{ig_user_id}/media`)."""
    clean_url = (image_url or "").strip()
    if not clean_url.startswith("https://"):
        raise ValueError(
            "Instagram feed publishing requires a publicly reachable https:// image_url."
        )
    params = {"image_url": clean_url}
    if caption and caption.strip():
        params["caption"] = caption.strip()
    return params


def publish_photo(
    access_token: str,
    ig_user_id: str,
    image_url: str,
    caption: str,
    poll_timeout_seconds: int = 60,
) -> dict[str, Any]:
    """Create an Instagram media container, wait until FINISHED, and publish it."""
    params = validate_media_params(image_url=image_url, caption=caption)
    params["access_token"] = access_token

    create_resp = requests.post(f"{GRAPH_BASE}/{ig_user_id}/media", data=params, timeout=20)
    create_resp.raise_for_status()
    creation_id = str(create_resp.json()["id"])

    deadline = time.time() + poll_timeout_seconds
    while time.time() < deadline:
        status_resp = requests.get(
            f"{GRAPH_BASE}/{creation_id}",
            params={"fields": "status_code", "access_token": access_token},
            timeout=15,
        )
        status_resp.raise_for_status()
        status_code = status_resp.json().get("status_code")
        if status_code in (None, "FINISHED"):
            break
        if status_code in ("ERROR", "EXPIRED"):
            raise RuntimeError(f"Instagram media container failed: status={status_code}")
        time.sleep(2)

    pub_resp = requests.post(
        f"{GRAPH_BASE}/{ig_user_id}/media_publish",
        data={"creation_id": creation_id, "access_token": access_token},
        timeout=20,
    )
    pub_resp.raise_for_status()
    return pub_resp.json()


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Instagram Login OAuth & Content Publishing CLI")
    parser.add_argument("--tokens-toml", default=None, help="Path to tokens.toml")
    parser.add_argument("--token-file", default=None, help="Path to Instagram JSON token cache")
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth", help="Start Instagram OAuth flow")
    auth_p.add_argument("--app-id", default=None)
    auth_p.add_argument("--app-secret", default=None)
    auth_p.add_argument("--redirect-uri", default=None)

    exch_p = sub.add_parser("exchange", help="Exchange OAuth authorization code for long-lived token")
    exch_p.add_argument("--code", required=True)
    exch_p.add_argument("--app-id", default=None)
    exch_p.add_argument("--app-secret", default=None)
    exch_p.add_argument("--redirect-uri", default=None)

    sub.add_parser("whoami", help="Verify cached Instagram token")

    post_p = sub.add_parser("post", help="Publish an image post on Instagram (or --dry-run)")
    post_p.add_argument("--image-url", required=True, help="Publicly accessible https:// image URL")
    post_p.add_argument("--body-file", required=True, help="UTF-8 caption file or '-' for stdin")
    post_p.add_argument("--llm-name", default=None)
    post_p.add_argument("--prompt", default=None)
    post_p.add_argument("--dry-run", action="store_true")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)

    if args.command == "auth":
        cached = authorize_interactively(
            app_id=args.app_id,
            app_secret=args.app_secret,
            redirect_uri=args.redirect_uri,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Authenticated Instagram: @{cached.get('username')} (id={cached.get('ig_user_id')})")
        return 0

    if args.command == "exchange":
        cached = authorize_with_code(
            code=args.code,
            app_id=args.app_id,
            app_secret=args.app_secret,
            redirect_uri=args.redirect_uri,
            token_file=args.token_file,
            tokens_toml=args.tokens_toml,
        )
        print(f"Authenticated Instagram: @{cached.get('username')} (id={cached.get('ig_user_id')})")
        return 0

    if args.command == "whoami":
        token, uid = load_access_token(token_file=args.token_file, tokens_toml=args.tokens_toml)
        me = fetch_me(token)
        print(f"Instagram account: @{me.get('username')} (id={uid})")
        return 0

    if args.command == "post":
        caption = read_text_with_attribution(args.body_file, args.llm_name, args.prompt)
        params = validate_media_params(args.image_url, caption)
        if args.dry_run:
            print("=== DRY RUN (not posted) ===")
            print(f"image_url: {params['image_url']}")
            print("---\n" + params.get("caption", ""))
            return 0
        token, uid = load_access_token(token_file=args.token_file, tokens_toml=args.tokens_toml)
        res = publish_photo(token, uid, args.image_url, caption)
        print(f"Published Instagram media id={res.get('id')}")
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
