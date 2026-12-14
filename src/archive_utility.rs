//! Internet Archive item curation helpers backed by `internetarchive-rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use internetarchive_rs::{
    Auth, DeleteOptions, InternetArchiveClient, ItemIdentifier, ItemMetadata, UploadOptions,
    UploadSpec,
};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::file_helper::FileHelperError;

pub type Result<T> = std::result::Result<T, FileHelperError>;

fn io_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveFileEntry {
    pub name: String,
    pub source: Option<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub artist: Option<String>,
    pub creator: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
}

/// Parse `[s3] access = ... / secret = ...` from `~/.config/internetarchive/ia.ini`.
pub fn parse_ia_ini(path: &Path) -> Option<(String, String)> {
    let raw = std::fs::read_to_string(path).ok()?;
    let mut in_s3 = false;
    let mut access = None;
    let mut secret = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let sec = trimmed[1..trimmed.len() - 1].trim();
            in_s3 = sec.eq_ignore_ascii_case("s3");
            continue;
        }
        if in_s3 {
            if let Some((k, v)) = trimmed.split_once('=') {
                let k = k.trim();
                let v = v.trim().trim_matches('"').trim_matches('\'').to_string();
                if k == "access" {
                    access = Some(v);
                } else if k == "secret" {
                    secret = Some(v);
                }
            }
        }
    }
    match (access, secret) {
        (Some(a), Some(s)) if !a.is_empty() && !s.is_empty() => Some((a, s)),
        _ => None,
    }
}

pub fn build_ia_client(config_file_path: Option<&Path>) -> Result<InternetArchiveClient> {
    let mut builder = InternetArchiveClient::builder();
    let default_cfg = PathBuf::from(
        std::env::var("HOME").unwrap_or_else(|_| "/home/vvasuki".to_string()),
    )
    .join(".config/internetarchive/ia.ini");
    let cfg = config_file_path.unwrap_or(&default_cfg);
    if let Some((access, secret)) = parse_ia_ini(cfg) {
        builder = builder.auth(Auth::new(access, secret));
    } else if let Ok(auth) = Auth::from_env() {
        builder = builder.auth(auth);
    }
    builder
        .build()
        .map_err(|e| io_err(format!("Failed building IA client: {e}")))
}

pub fn get_remote_name(repo_base: Option<&str>, file_path: &str) -> String {
    let basename = Path::new(file_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(file_path)
        .to_string();
    match repo_base {
        Some(base) if !base.is_empty() => {
            let escaped = regex::escape(base);
            if let Ok(re) = Regex::new(&format!("{escaped}/*")) {
                re.replace(file_path, "").into_owned()
            } else {
                basename
            }
        }
        _ => basename,
    }
}

pub fn collect_dir_files(repo_base: &str, file_patterns: &[String]) -> Result<Vec<String>> {
    let base = Path::new(repo_base);
    let mut paths = std::collections::BTreeSet::new();
    for pat in file_patterns {
        let full_pat = base.join(pat).to_string_lossy().into_owned();
        let entries = glob::glob(&full_pat)
            .map_err(|e| io_err(format!("Invalid glob pattern {full_pat}: {e}")))?;
        for entry in entries.flatten() {
            if entry.is_file() {
                paths.insert(entry.to_string_lossy().into_owned());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

pub fn filter_matching_files(file_ids: &[String], pattern: &str) -> Result<Vec<String>> {
    let anchored = format!("^(?:{pattern})$");
    let re = Regex::new(&anchored)
        .map_err(|e| io_err(format!("Invalid regex {pattern}: {e}")))?;
    Ok(file_ids
        .iter()
        .filter(|id| re.is_match(id))
        .cloned()
        .collect())
}

pub fn select_unaccounted_for_files(
    original_item_file_names: &[String],
    local_files_or_dir: &[String],
) -> Vec<String> {
    let local_basenames: std::collections::HashSet<String> = local_files_or_dir
        .iter()
        .filter_map(|p| Path::new(p).file_name().and_then(|s| s.to_str()))
        .map(|s| s.to_string())
        .collect();
    original_item_file_names
        .iter()
        .filter(|name| !local_basenames.contains(*name))
        .cloned()
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveItemSnapshot {
    pub archive_id: String,
    pub exists: bool,
    pub files: Vec<ArchiveFileEntry>,
    pub original_item_files: Vec<ArchiveFileEntry>,
    pub original_item_file_names: Vec<String>,
    pub download_base_url: String,
}

pub fn fetch_item_snapshot(
    archive_id: &str,
    config_file_path: Option<&Path>,
) -> Result<ArchiveItemSnapshot> {
    let client = build_ia_client(config_file_path)?;
    let ident = ItemIdentifier::new(archive_id)
        .map_err(|e| io_err(format!("Invalid IA identifier {archive_id}: {e}")))?;
    let rt = runtime()?;
    let item = rt
        .block_on(client.get_item(&ident))
        .map_err(|e| io_err(format!("IA get_item({archive_id}) failed: {e}")))?;

    let mut files = Vec::new();
    let mut original_files = Vec::new();
    for f in &item.files {
        let extra = &f.extra;
        let entry = ArchiveFileEntry {
            name: f.name.clone(),
            source: f.source.clone(),
            size: f.size,
            md5: f.md5.clone(),
            artist: extra.get("artist").and_then(|v| v.as_str()).map(str::to_string),
            creator: extra.get("creator").and_then(|v| v.as_str()).map(str::to_string),
            title: extra.get("title").and_then(|v| v.as_str()).map(str::to_string),
            album: extra.get("album").and_then(|v| v.as_str()).map(str::to_string),
            album_artist: extra
                .get("album_artist")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        };
        if f.source.as_deref() == Some("original")
            && !f.name.starts_with(archive_id)
            && !f.name.starts_with('_')
        {
            original_files.push(entry.clone());
        }
        files.push(entry);
    }

    let mut original_names: Vec<String> = original_files.iter().map(|x| x.name.clone()).collect();
    original_names.sort();

    Ok(ArchiveItemSnapshot {
        archive_id: archive_id.to_string(),
        exists: !item.files.is_empty() || !item.metadata.as_map().is_empty(),
        files,
        original_item_files: original_files,
        original_item_file_names: original_names,
        download_base_url: format!("https://archive.org/download/{archive_id}"),
    })
}

fn json_to_item_metadata(map: &BTreeMap<String, serde_json::Value>) -> ItemMetadata {
    serde_json::from_value(serde_json::Value::Object(
        map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
    ))
    .unwrap_or_default()
}

pub fn modify_item_metadata(
    archive_id: &str,
    metadata: &BTreeMap<String, serde_json::Value>,
    config_file_path: Option<&Path>,
) -> Result<()> {
    let client = build_ia_client(config_file_path)?;
    let ident = ItemIdentifier::new(archive_id)
        .map_err(|e| io_err(format!("Invalid IA identifier {archive_id}: {e}")))?;
    let item_meta = json_to_item_metadata(metadata);
    let rt = runtime()?;
    rt.block_on(client.update_item_metadata(&ident, &item_meta))
        .map_err(|e| io_err(format!("IA update_item_metadata({archive_id}) failed: {e}")))?;
    Ok(())
}

pub fn delete_remote_files(
    archive_id: &str,
    files_to_delete: &[String],
    cascade_delete: bool,
    config_file_path: Option<&Path>,
) -> Result<()> {
    if files_to_delete.is_empty() {
        return Ok(());
    }
    let client = build_ia_client(config_file_path)?;
    let ident = ItemIdentifier::new(archive_id)
        .map_err(|e| io_err(format!("Invalid IA identifier {archive_id}: {e}")))?;
    let opts = DeleteOptions {
        cascade_delete,
        keep_old_version: false,
    };
    let rt = runtime()?;
    for file_id in files_to_delete {
        rt.block_on(client.delete_file(&ident, file_id, &opts))
            .map_err(|e| io_err(format!("IA delete_file({archive_id}, {file_id}) failed: {e}")))?;
    }
    Ok(())
}

pub fn upload_files(
    archive_id: &str,
    remote_to_local: &[(String, String)],
    metadata: Option<&BTreeMap<String, serde_json::Value>>,
    config_file_path: Option<&Path>,
    queue_derive: bool,
) -> Result<()> {
    if remote_to_local.is_empty() {
        return Ok(());
    }
    let client = build_ia_client(config_file_path)?;
    let ident = ItemIdentifier::new(archive_id)
        .map_err(|e| io_err(format!("Invalid IA identifier {archive_id}: {e}")))?;
    let opts = UploadOptions {
        skip_derive: !queue_derive,
        keep_old_version: false,
        interactive_priority: false,
        size_hint: None,
    };
    let rt = runtime()?;
    if let Some(meta) = metadata {
        if !meta.is_empty() {
            let item_meta = json_to_item_metadata(meta);
            let _ = rt.block_on(client.update_item_metadata(&ident, &item_meta));
        }
    }
    for (remote_name, local_path) in remote_to_local {
        let spec = UploadSpec::from_path_as(local_path, remote_name)
            .map_err(FileHelperError::Io)?;
        rt.block_on(client.upload_file(&ident, &spec, &opts))
            .map_err(|e| io_err(format!("IA upload_file({remote_name}) failed: {e}")))?;
    }
    Ok(())
}

pub fn download_files(
    archive_id: &str,
    remote_names: &[String],
    destination_dir: &Path,
    file_prefix: &str,
    skip_existing: bool,
    config_file_path: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(destination_dir)?;
    let client = build_ia_client(config_file_path)?;
    let ident = ItemIdentifier::new(archive_id)
        .map_err(|e| io_err(format!("Invalid IA identifier {archive_id}: {e}")))?;
    let rt = runtime()?;
    let mut downloaded = Vec::new();
    for remote_name in remote_names {
        let base = Path::new(remote_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(remote_name);
        let out_file = destination_dir.join(format!("{file_prefix}{base}"));
        if skip_existing && out_file.exists() {
            continue;
        }
        rt.block_on(client.download_to_path(&ident, remote_name, &out_file))
            .map_err(|e| io_err(format!("IA download_to_path({remote_name}) failed: {e}")))?;
        downloaded.push(out_file);
    }
    Ok(downloaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_remote_name_and_matching() {
        assert_eq!(get_remote_name(None, "/a/b/c.mp3"), "c.mp3");
        assert_eq!(get_remote_name(Some("/a"), "/a/b/c.mp3"), "b/c.mp3");
        let files = vec!["a.mp3".into(), "b.txt".into(), "c.mp3".into()];
        assert_eq!(
            filter_matching_files(&files, r".*\.mp3").unwrap(),
            vec!["a.mp3".to_string(), "c.mp3".to_string()]
        );
        assert_eq!(
            select_unaccounted_for_files(&files, &["/tmp/a.mp3".into()]),
            vec!["b.txt".to_string(), "c.mp3".to_string()]
        );
    }

    #[test]
    fn test_parse_ia_ini() {
        let tmp = std::env::temp_dir().join("test_ia_ini.ini");
        std::fs::write(&tmp, "[s3]\naccess = myacc\nsecret = mysec\n").unwrap();
        assert_eq!(parse_ia_ini(&tmp), Some(("myacc".into(), "mysec".into())));
        let _ = std::fs::remove_file(&tmp);
    }
}
