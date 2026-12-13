"""Thin Python shell over the Rust `creds` core."""

from curation_utils import _core

get_toml_value = _core.get_toml_value
