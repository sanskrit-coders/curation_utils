"""Thin Python shell over the Rust `social::x_post` core (`curation_utils._core`)."""

from __future__ import annotations

import argparse
from typing import Any, Mapping, Sequence

from curation_utils import _core
from curation_utils.social._oauth import read_text_with_attribution

DEFAULT_REDIRECT_URI = "http://localhost:18766/callback"
DEFAULT_SCOPES = ("tweet.read", "tweet.write", "users.read", "offline.access")

default_token_file = _core.x_default_token_file


def authorize_pkce(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    return _core.x_authorize_pkce(
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        scopes=list(scopes),
        token_file=token_file,
        tokens_toml=tokens_toml,
        timeout_seconds=timeout_seconds,
    )


def refresh_pkce_token(
    cached: Mapping[str, Any],
    client_secret: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.x_refresh_pkce_token(
        dict(cached),
        client_secret=client_secret,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def build_session(
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, Any]:
    return _core.x_resolve_session_summary(
        oauth1_json=oauth1_json,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def build_post_payload(text: str, reply_to_id: str | None = None) -> dict[str, Any]:
    return _core.x_build_post_payload(text, reply_to_id=reply_to_id)


def whoami(
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.x_whoami(
        oauth1_json=oauth1_json,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def publish_post(
    text: str,
    reply_to_id: str | None = None,
    oauth1_json: str | None = None,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.x_publish_post(
        text,
        reply_to_id=reply_to_id,
        oauth1_json=oauth1_json,
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="X (x.com) API v2 OAuth & posting CLI (Rust-backed)")
    parser.add_argument("--tokens-toml", default=None)
    parser.add_argument("--token-file", default=None)
    parser.add_argument("--oauth1-json", default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth")
    auth_p.add_argument("--client-id", default=None)
    auth_p.add_argument("--client-secret", default=None)
    auth_p.add_argument("--redirect-uri", default=None)

    sub.add_parser("whoami")

    post_p = sub.add_parser("post")
    post_p.add_argument("--body-file", required=True)
    post_p.add_argument("--reply-to", default=None)
    post_p.add_argument("--llm-name", default=None)
    post_p.add_argument("--prompt", default=None)
    post_p.add_argument("--dry-run", action="store_true")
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
        info = whoami(oauth1_json=args.oauth1_json, token_file=args.token_file, tokens_toml=args.tokens_toml)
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
