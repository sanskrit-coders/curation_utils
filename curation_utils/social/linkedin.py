"""Thin Python shell over the Rust `social::linkedin` core (`curation_utils._core`)."""

from __future__ import annotations

import argparse
from typing import Any, Mapping, Sequence

from curation_utils import _core
from curation_utils.social._oauth import read_text_with_attribution

DEFAULT_REDIRECT_URI = "http://localhost:18765/callback"
DEFAULT_SCOPES = ("openid", "profile", "w_member_social")
DEFAULT_API_VERSION = "202610"

default_token_file = _core.linkedin_default_token_file


def resolve_app_credentials(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    tokens_toml: str | None = None,
) -> tuple[str, str, str]:
    return _core.linkedin_resolve_app_credentials(
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        tokens_toml=tokens_toml,
    )


def fetch_userinfo(access_token: str) -> dict[str, Any]:
    return _core.linkedin_fetch_userinfo(access_token)


def exchange_code(
    code_or_url: str,
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
) -> dict[str, Any]:
    return _core.linkedin_exchange_code(
        code_or_url,
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        scopes=list(scopes),
        token_file=token_file,
        tokens_toml=tokens_toml,
    )


def authorize_interactively(
    client_id: str | None = None,
    client_secret: str | None = None,
    redirect_uri: str | None = None,
    scopes: Sequence[str] = DEFAULT_SCOPES,
    token_file: str | None = None,
    tokens_toml: str | None = None,
    timeout_seconds: int = 180,
) -> dict[str, Any]:
    return _core.linkedin_authorize_interactively(
        client_id=client_id,
        client_secret=client_secret,
        redirect_uri=redirect_uri,
        scopes=list(scopes),
        token_file=token_file,
        tokens_toml=tokens_toml,
        timeout_seconds=timeout_seconds,
    )


def load_access_token(
    token_file: str | None = None,
    tokens_toml: str | None = None,
    interactive: bool = False,
) -> tuple[str, str]:
    return _core.linkedin_load_access_token(
        token_file=token_file,
        tokens_toml=tokens_toml,
        interactive=interactive,
    )


def build_post_request(
    author_urn: str,
    commentary: str,
    visibility: str = "PUBLIC",
    api_version: str = DEFAULT_API_VERSION,
) -> tuple[dict[str, str], dict[str, Any]]:
    return _core.linkedin_build_post_request(
        author_urn,
        commentary,
        visibility=visibility,
        api_version=api_version,
    )


def publish_post(
    access_token: str,
    author_urn: str,
    commentary: str,
    visibility: str = "PUBLIC",
    api_version: str = DEFAULT_API_VERSION,
) -> Mapping[str, Any]:
    return _core.linkedin_publish_post(
        access_token,
        author_urn,
        commentary,
        visibility=visibility,
        api_version=api_version,
    )


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="LinkedIn OAuth 2.0 + Posts API CLI (Rust-backed)")
    parser.add_argument("--tokens-toml", default=None)
    parser.add_argument("--token-file", default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    auth_p = sub.add_parser("auth")
    auth_p.add_argument("--client-id", default=None)
    auth_p.add_argument("--client-secret", default=None)
    auth_p.add_argument("--redirect-uri", default=None)

    exch_p = sub.add_parser("exchange")
    exch_p.add_argument("--code", required=True)
    exch_p.add_argument("--client-id", default=None)
    exch_p.add_argument("--client-secret", default=None)
    exch_p.add_argument("--redirect-uri", default=None)

    sub.add_parser("whoami")

    post_p = sub.add_parser("post")
    post_p.add_argument("--body-file", required=True)
    post_p.add_argument("--visibility", default="PUBLIC", choices=("PUBLIC", "CONNECTIONS"))
    post_p.add_argument("--llm-name", default=None)
    post_p.add_argument("--prompt", default=None)
    post_p.add_argument("--dry-run", action="store_true")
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
