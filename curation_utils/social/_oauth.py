"""Thin Python shell over the Rust `social::oauth` core (`curation_utils._core`)."""

from __future__ import annotations

import os
from typing import Any, Mapping

from curation_utils import _core

DEFAULT_TOKENS_TOML = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/tokens.toml"
)
DEFAULT_SOCIAL_DIR = os.path.expanduser(
    "~/gitland/vvasuki-git/sysconf/kunchikA/social"
)

default_tokens_toml = _core.social_default_tokens_toml
generate_pkce_pair = _core.social_generate_pkce_pair


def load_toml_section(section: str, tokens_toml: str | None = None) -> dict[str, Any]:
    return _core.social_load_toml_section(section, tokens_toml=tokens_toml)


def default_social_token_file(filename: str, social_dir: str | None = None) -> str:
    return _core.social_default_token_file(filename, social_dir=social_dir)


def load_json_cache(token_file: str) -> dict[str, Any] | None:
    return _core.social_load_json_cache(token_file)


def save_json_cache(token_file: str, payload: Mapping[str, Any]) -> str:
    return _core.social_save_json_cache(token_file, dict(payload))


def build_authorize_url(auth_endpoint: str, params: Mapping[str, str]) -> str:
    return _core.social_build_authorize_url(auth_endpoint, [(str(k), str(v)) for k, v in params.items()])


def extract_code_from_input(code_or_url: str, expected_state: str | None = None) -> str:
    return _core.social_extract_code_from_input(code_or_url, expected_state=expected_state)


def run_localhost_oauth_callback(
    authorize_url: str,
    redirect_uri: str,
    expected_state: str,
    timeout_seconds: int = 180,
    open_browser: bool = True,
) -> str:
    return _core.social_run_localhost_oauth_callback(
        authorize_url,
        redirect_uri,
        expected_state,
        timeout_seconds=timeout_seconds,
        open_browser=open_browser,
    )


def read_text_with_attribution(
    body_file: str,
    llm_name: str | None = None,
    prompt: str | None = None,
) -> str:
    return _core.social_read_text_with_attribution(body_file, llm_name=llm_name, prompt=prompt)
