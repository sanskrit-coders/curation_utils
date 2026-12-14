"""Thin Python shell over the Rust `social::instagram` core (`curation_utils._core`)."""

from __future__ import annotations

import argparse
from typing import Any, Sequence

from curation_utils import _core
from curation_utils.social._oauth import read_text_with_attribution

DEFAULT_REDIRECT_URI = "https://localhost:18767/callback/"
DEFAULT_SCOPES = ("instagram_business_basic", "instagram_business_content_publish")

default_token_file = _core.ig_default_token_file
fetch_me = _core.ig_fetch_me


def authorize_with_code(
    code: str,
    app_id: str | None = None,
    app_secret: str | None = None,
    redirect_uri: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.ig_authorize_with_code(
        code,
        app_id=app_id,
        app_secret=app_secret,
        redirect_uri=redirect_uri,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def authorize_interactively(
    app_id: str | None = None,
    app_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    return _core.ig_authorize_interactively(
        app_id=app_id,
        app_secret=app_secret,
        redirect_uri=redirect_uri,
        scopes=list(scopes),
        token_file=token_file,
        tokens_toml=tokens_toml,
        timeout_seconds=timeout_seconds,
    )


def load_access_token(
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, str]:
    return _core.ig_load_access_token(token_file=token_file, tokens_toml=tokens_toml)


def validate_media_params(image_url: str | None, caption: str) -> dict[str, str]:
    return _core.ig_validate_media_params(image_url, caption)


def publish_photo(
    access_token: str,
    ig_user_id: str,
    image_url: str,
    caption: str,
    poll_timeout_seconds: int = 60,
) -> dict[str, Any]:
    return _core.ig_publish_photo(
        access_token,
        ig_user_id,
        image_url,
        caption,
        poll_timeout_seconds=poll_timeout_seconds,
    )


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Instagram Login OAuth & Content Publishing CLI (Rust-backed)")
    parser.add_argument("--tokens-toml", default=None)
    parser.add_argument("--token-file", default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth")
    auth_p.add_argument("--app-id", default=None)
    auth_p.add_argument("--app-secret", default=None)
    auth_p.add_argument("--redirect-uri", default=None)

    exch_p = sub.add_parser("exchange")
    exch_p.add_argument("--code", required=True)
    exch_p.add_argument("--app-id", default=None)
    exch_p.add_argument("--app-secret", default=None)
    exch_p.add_argument("--redirect-uri", default=None)

    sub.add_parser("whoami")

    post_p = sub.add_parser("post")
    post_p.add_argument("--image-url", required=True)
    post_p.add_argument("--body-file", required=True)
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
