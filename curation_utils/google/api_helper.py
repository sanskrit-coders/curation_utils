"""Thin Python shell over the Rust `google::api_helper` core (`curation_utils._core`)."""

from curation_utils import _core


def perform_oauth(client_secrets_file, scopes, token_file_path=None):
  _core.google_perform_oauth(client_secrets_file, list(scopes), token_file_path)


def get_api_request_dict(properties):
  return _core.google_get_api_request_dict(dict(properties))
