//! Port of `curation_utils.creds`: dotted-key lookup in a TOML tokens file.

use std::fs;
use std::path::Path;

use crate::Result;

/// Default tokens file (same hardcoded path as the Python implementation).
pub const DEFAULT_TOKENS_PATH: &str = "/home/vvasuki/gitland/vvasuki-git/sysconf/kunchikA/tokens.toml";

/// Look up `key` (dot-separated) in the TOML file at `path`; returns
/// `default` when any component is missing or a non-table is traversed.
pub fn get_toml_value(key: &str, path: &Path, default: Option<toml::Value>) -> Result<Option<toml::Value>> {
  let text = fs::read_to_string(path)?;
  let data: toml::Value = text
    .parse::<toml::Value>()
    .map_err(|e| crate::file_helper::FileHelperError::Message(e.to_string()))?;
  let mut value = &data;
  for part in key.split('.') {
    match value.as_table().and_then(|t| t.get(part)) {
      Some(v) => value = v,
      None => return Ok(default),
    }
  }
  Ok(Some(value.clone()))
}
