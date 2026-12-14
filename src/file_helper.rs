//! Port of `curation_utils.file_helper` — bad-char cleanup, path
//! sanitising, transliteration-based storage names, and file operations.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::transliteration::{
  self, TransliterationError, ALL_ROMAN_SCHEME_IDS, CAPITALIZABLE_SCHEME_IDS,
};

#[derive(Debug, thiserror::Error)]
pub enum FileHelperError {
  #[error(transparent)]
  Io(#[from] io::Error),
  #[error(transparent)]
  Transliteration(#[from] TransliterationError),
  #[error("{0}")]
  Message(String),
  /// Unrecoverable cleanup failure — the Python original calls
  /// `logging.fatal` + `sys.exit(1)` here.
  #[error("{0}")]
  Fatal(String),
}

pub type Result<T> = std::result::Result<T, FileHelperError>;

fn err_msg(msg: impl Into<String>) -> FileHelperError {
  FileHelperError::Message(msg.into())
}

/// Strip characters in `[NBSP, U+FEFF, \r, U+200B]` (the Python
/// `re_chars_to_remove` set).
pub fn clear_bad_chars(s: &str) -> String {
  s.chars()
    .filter(|c| !matches!(c, '\u{00a0}' | '\u{feff}' | '\r' | '\u{200b}'))
    .collect()
}

/// Detect the encoding of a file (streaming, like chardet's
/// `UniversalDetector.feed` per line). Returns the WHATWG encoding name,
/// e.g. `"UTF-8"`.
pub fn detect_encoding(file_path: &Path) -> Result<Option<String>> {
  let file = fs::File::open(file_path)?;
  let mut reader = BufReader::new(file);
  let mut detector = chardetng::EncodingDetector::new();
  let mut line = Vec::new();
  loop {
    line.clear();
    let n = reader.read_until(b'\n', &mut line)?;
    if n == 0 {
      break;
    }
    detector.feed(&line, false);
  }
  Ok(Some(detector.guess(None, false).name().to_string()))
}

fn is_utf8_name(name: &str) -> bool {
  name.eq_ignore_ascii_case("utf-8") || name.eq_ignore_ascii_case("utf8")
}

/// Transcode a non-UTF-8 file to UTF-8 in place (via `<path>.utf.local`).
pub fn unicodify(file_path: &Path) -> Result<()> {
  let encoding_name = match detect_encoding(file_path)? {
    Some(name) => name,
    None => return Ok(()),
  };
  if is_utf8_name(&encoding_name) {
    return Ok(());
  }
  let encoding = encoding_rs::Encoding::for_label(encoding_name.as_bytes())
    .ok_or_else(|| err_msg(format!("unknown encoding {encoding_name}")))?;
  let bytes = fs::read(file_path)?;
  let (decoded, _, _) = encoding.decode(&bytes);
  let tmp_path = format!("{}.utf.local", file_path.display());
  fs::write(&tmp_path, decoded.as_bytes())?;
  fs::rename(&tmp_path, file_path)?;
  Ok(())
}

/// Read a UTF-8 file, strip bad chars and rewrite it. On decode failure,
/// `unicodify` and retry. Mirrors the Python implementation including its
/// `dry_run` behaviour (the file is opened for writing — truncating it —
/// before the dry-run check).
pub fn clear_bad_chars_in_file(file_path: &Path, dry_run: bool) -> Result<()> {
  let read_clean = |p: &Path| -> std::result::Result<String, io::Error> {
    let text = fs::read_to_string(p)?;
    Ok(clear_bad_chars(&text))
  };
  let text = match read_clean(file_path) {
    Ok(t) => t,
    Err(_) => {
      unicodify(file_path)?;
      read_clean(file_path).map_err(|e| {
        FileHelperError::Fatal(format!("could not clean bad chars in {}: {e}", file_path.display()))
      })?
    }
  };
  let mut out = fs::OpenOptions::new()
    .write(true)
    .truncate(true)
    .open(file_path)?;
  if !dry_run {
    out.write_all(text.as_bytes())?;
  } else {
    eprintln!("{text}");
  }
  Ok(())
}

/// Concatenate files byte-wise into `output_path` (creating parent dirs),
/// optionally adding a newline between files.
pub fn concatenate_files(
  input_path_list: &[PathBuf],
  output_path: &Path,
  add_newline_inbetween: bool,
) -> Result<()> {
  if let Some(parent) = output_path.parent() {
    if !parent.as_os_str().is_empty() {
      fs::create_dir_all(parent)?;
    }
  }
  let mut outfile = fs::File::create(output_path)?;
  for f in input_path_list {
    let bytes = fs::read(f)?;
    outfile.write_all(&bytes)?;
    if add_newline_inbetween {
      outfile.write_all(b"\n")?;
    }
  }
  Ok(())
}

fn boundary_spaces_regex() -> Regex {
  Regex::new(r"(^|/) +| +($|/)").unwrap()
}

/// Sanitise a path string: fold Unicode dashes, ß→ss, NFD-fold diacritics
/// away, delete everything outside `[a-zA-Z0-9 _\-~./]`, strip boundary
/// spaces per segment, map `X.a` (avagraha) to `X-`, spaces to `_`,
/// collapse runs of 2+ underscores to `__`, and drop `_` before `.`/`/`.
pub fn clean_file_path(file_path: &str) -> String {
  let mut out: String = file_path.trim().to_string();
  out = out.replace(['\u{2013}', '\u{2014}', '\u{2212}', '\u{2011}'], "-");
  out = out.replace("ß", "ss").replace("ẞ", "SS");
  out = out.nfd().collect();
  out.retain(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '~' | '.' | '/'));
  // Strip spaces at path-segment boundaries.
  out = boundary_spaces_regex().replace_all(&out, "$1$2").into_owned();
  out = Regex::new(r"(\S)\.a")
    .unwrap()
    .replace_all(&out, "$1-")
    .into_owned();
  out = Regex::new(r" +").unwrap().replace_all(&out, "_").into_owned();
  out = Regex::new(r"__+").unwrap().replace_all(&out, "__").into_owned();
  out = Regex::new(r"_([./])").unwrap().replace_all(&out, "$1").into_owned();
  out
}

/// Clean each `.`-separated segment of a file name with
/// [`clean_file_path`], mapping `/` to `_SLASH_`.
pub fn clean_file_name(name: &str) -> String {
  name
    .split('.')
    .map(|part| clean_file_path(part).replace('/', "_SLASH_"))
    .collect::<Vec<_>>()
    .join(".")
}

/// Recursively rename every path under `dir_path` whose cleaned form
/// differs. Paths are collected first (matching the Python), then renamed
/// in walk order.
pub fn clean_file_names(dir_path: &Path, dry_run: bool) -> Result<()> {
  let paths = walk_all(dir_path)?;
  for path in paths {
    let path_str = path.to_string_lossy().into_owned();
    let dest_path = clean_file_path(&path_str);
    if path_str != dest_path && !dry_run {
      fs::rename(&path, &dest_path)?;
    }
  }
  Ok(())
}

/// Depth-first walk collecting dirs and files (parent before children).
pub fn walk_all(root: &Path) -> Result<Vec<PathBuf>> {
  let mut out = Vec::new();
  fn visit(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = fs::read_dir(dir)?;
    for entry in entries {
      let entry = entry?;
      let path = entry.path();
      out.push(path.clone());
      if path.is_dir() {
        visit(&path, out)?;
      }
    }
    Ok(())
  }
  if root.is_dir() {
    visit(root, &mut out)?;
  }
  Ok(out)
}

/// Match a `Path.glob`-style pattern (`**`, `*`, `?` segments) against a
/// relative path string.
pub fn glob_match(pattern: &str, path: &str) -> bool {
  let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
  let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
  fn seg_match(pat: &str, text: &str) -> bool {
    // Wildcard match within one segment.
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
      if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
        pi += 1;
        ti += 1;
      } else if pi < p.len() && p[pi] == '*' {
        star = pi;
        mark = ti;
        pi += 1;
      } else if star != usize::MAX {
        pi = star + 1;
        mark += 1;
        ti = mark;
      } else {
        return false;
      }
    }
    while pi < p.len() && p[pi] == '*' {
      pi += 1;
    }
    pi == p.len()
  }
  fn rec(pat: &[&str], path: &[&str]) -> bool {
    if pat.is_empty() {
      return path.is_empty();
    }
    if pat[0] == "**" {
      for skip in 0..=path.len() {
        if rec(&pat[1..], &path[skip..]) {
          return true;
        }
      }
      return false;
    }
    if path.is_empty() {
      return false;
    }
    seg_match(pat[0], path[0]) && rec(&pat[1..], &path[1..])
  }
  rec(&pat_segs, &path_segs)
}

/// Collect paths under `dir_path` matching `pattern` (relative glob,
/// depth-first walk order).
pub fn glob_paths(dir_path: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
  let mut out = Vec::new();
  for path in walk_all(dir_path)? {
    let rel = path
      .strip_prefix(dir_path)
      .unwrap_or(&path)
      .to_string_lossy()
      .into_owned();
    if glob_match(pattern, &rel.replace('\\', "/")) {
      out.push(path);
    }
  }
  Ok(out)
}

/// Copy every file matching `file_pattern` under `source_dir` to the
/// corresponding location under `dest_dir` (string prefix replacement,
/// as in the Python). `file_name_filter` optionally filters paths.
pub fn copy_file_tree(
  source_dir: &str,
  dest_dir: &str,
  file_pattern: &str,
  mut file_name_filter: Option<&mut dyn FnMut(&Path) -> bool>,
) -> Result<()> {
  let mut file_paths = glob_paths(Path::new(source_dir), file_pattern)?;
  file_paths.sort();
  if let Some(filter) = file_name_filter.as_deref_mut() {
    file_paths.retain(|p| filter(p));
  }
  for file_path in file_paths {
    let dest_path = file_path.to_string_lossy().replace(source_dir, dest_dir);
    if let Some(parent) = Path::new(&dest_path).parent() {
      fs::create_dir_all(parent)?;
    }
    fs::copy(&file_path, &dest_path)?;
  }
  Ok(())
}

/// Download `url` to `filepath` (default: basename of the URL path).
/// Returns the filepath written.
pub fn download_file(url: &str, filepath: Option<&str>) -> Result<String> {
  let filepath = match filepath {
    Some(p) => p.to_string(),
    None => {
      let path_part = url.split(['?', '#']).next().unwrap_or(url);
      let name = path_part.rsplit('/').next().unwrap_or("");
      name.to_string()
    }
  };
  let response = ureq::get(url)
    .call()
    .map_err(|e| err_msg(format!("download failed for {url}: {e}")))?;
  let mut bytes = Vec::new();
  response
    .into_body()
    .into_reader()
    .read_to_end(&mut bytes)
    .map_err(|e| err_msg(format!("download failed for {url}: {e}")))?;
  fs::write(&filepath, &bytes)?;
  Ok(filepath)
}

/// Remove empty directories bottom-up starting at `path`.
pub fn remove_empty_dirs(path: &Path) -> Result<()> {
  fn remove_dir_if_empty(path: &Path) {
    let _ = fs::remove_dir(path);
  }
  remove_dir_if_empty(path);
  let mut stack = vec![path.to_path_buf()];
  let mut dirs = Vec::new();
  while let Some(dir) = stack.pop() {
    if dir.is_dir() {
      dirs.push(dir.clone());
      if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
          let p = entry.path();
          if p.is_dir() {
            stack.push(p);
          }
        }
      }
    }
  }
  dirs.reverse();
  for dir in dirs {
    remove_dir_if_empty(&dir);
  }
  Ok(())
}

/// Build a filesystem-safe storage name from `text` in `source_script`
/// (auto-detected when `None`). Faithful port of the Python pipeline —
/// note in particular that non-capitalizable roman sources are passed
/// through untransliterated.
pub fn get_storage_name(
  text: &str,
  source_script: Option<&str>,
  max_length: Option<usize>,
  maybe_use_dravidian_variant: &str,
  mixed_languages_in_titles: bool,
) -> Result<String> {
  let mut source_script = source_script
    .map(|s| s.to_string())
    .unwrap_or_else(|| transliteration::detect(text).to_string());
  let mut text_optitrans = text.to_string();
  text_optitrans = Regex::new(r"/ *").unwrap().replace_all(&text_optitrans, "__").into_owned();
  text_optitrans = Regex::new(r"\.").unwrap().replace_all(&text_optitrans, "_").into_owned();
  if ALL_ROMAN_SCHEME_IDS.contains(&source_script.as_str()) {
    if CAPITALIZABLE_SCHEME_IDS.contains(&source_script.as_str()) {
      if mixed_languages_in_titles {
        text_optitrans = transliteration::mark_off_non_indic_in_line(&text_optitrans, "IAST");
      }
      text_optitrans = transliteration::transliterate_to_optitrans(
        &text_optitrans,
        &source_script,
        maybe_use_dravidian_variant,
        true,
      )?;
      if source_script == "iast" {
        text_optitrans = text_optitrans.replace('|', "_");
      }
    }
    // Non-capitalizable roman sources pass through untransliterated.
  } else {
    if source_script == "tamil" {
      text_optitrans = transliteration::transliterate_tamil_to_devanagari(&text_optitrans)?;
      source_script = "devanagari".to_string();
    }
    text_optitrans = transliteration::transliterate_to_optitrans(
      &text_optitrans,
      &source_script,
      maybe_use_dravidian_variant,
      false,
    )?;
  }
  let mut storage_name = clean_file_path(&text_optitrans);
  if let Some(max_len) = max_length {
    if storage_name.chars().count() > max_len {
      storage_name = storage_name.chars().take(max_len).collect();
      storage_name = storage_name.trim_end_matches(['_', '-']).to_string();
    }
  }
  Ok(storage_name)
}

fn split_extension(file_name: &str) -> (String, String) {
  // os.path.splitext semantics: dot in last segment, not at segment start.
  let basename_start = file_name.rfind('/').map(|i| i + 1).unwrap_or(0);
  match file_name[basename_start..].rfind('.') {
    Some(dot_rel) if dot_rel > 0 => {
      let dot = basename_start + dot_rel;
      (file_name[..dot].to_string(), file_name[dot..].to_string())
    }
    _ => (file_name.to_string(), String::new()),
  }
}

/// Storage-path variant of [`get_storage_name`]: applied per `/`-segment,
/// keeping the file extension.
pub fn get_storage_path(
  file_path: &str,
  source_script: &str,
  max_length: Option<usize>,
  mixed_languages_in_titles: bool,
  maybe_use_dravidian_variant: &str,
) -> Result<String> {
  let mut texts: Vec<String> = file_path.split('/').map(|s| s.to_string()).collect();
  if let Some(last) = texts.last_mut() {
    let (basename, ext) = split_extension(last);
    let _ = ext;
    *last = basename;
  }
  let (_, extension) = split_extension(file_path);
  let mut parts = Vec::new();
  for t in &texts {
    parts.push(get_storage_name(
      t,
      Some(source_script),
      max_length,
      maybe_use_dravidian_variant,
      mixed_languages_in_titles,
    )?);
  }
  Ok(parts.join("/") + extension.as_str())
}

/// Rename all paths under `dir_path` to their storage names (reversed
/// sorted order, collision suffixes `__2`, `__3`, ...).
pub fn rename_files_with_storage_name(
  dir_path: &Path,
  source_script: Option<&str>,
  dry_run: bool,
  max_length: usize,
) -> Result<()> {
  let mut paths = walk_all(dir_path)?;
  paths.sort();
  paths.reverse();
  let mut dest_paths: Vec<String> = Vec::new();
  for fpath in paths {
    let fpath_str = fpath.to_string_lossy().into_owned();
    let dest_path = get_storage_path(
      &fpath_str,
      source_script.unwrap_or("devanagari"),
      Some(max_length),
      true,
      "no",
    )?;
    // Python: get_storage_path defaults variant="no"; script None → detect per segment.
    let dest_path = if source_script.is_none() {
      let mut texts: Vec<String> = fpath_str.split('/').map(|s| s.to_string()).collect();
      let (basename, _) = split_extension(texts.last().unwrap());
      *texts.last_mut().unwrap() = basename;
      let (_, extension) = split_extension(&fpath_str);
      let mut parts = Vec::new();
      for t in &texts {
        parts.push(get_storage_name(t, None, Some(max_length), "no", true)?);
      }
      parts.join("/") + extension.as_str()
    } else {
      dest_path
    };
    if fpath_str != dest_path {
      let mut candidate = dest_path.clone();
      let mut i = 1;
      while Path::new(&candidate).exists() || dest_paths.contains(&candidate) {
        i += 1;
        let (stem, ext) = split_extension(&dest_path);
        candidate = format!("{stem}__{i}{ext}");
      }
      dest_paths.push(candidate.clone());
      if !dry_run {
        fs::rename(&fpath_str, &candidate)?;
      }
    }
  }
  Ok(())
}

/// Copy the latest version of each file over older copies, matching by
/// basename or by basename with the first `_`-segment stripped.
pub fn substitute_with_latest(
  paths_in: &[PathBuf],
  latest_file_paths: &[PathBuf],
  dry_run: bool,
) -> Result<()> {
  let basenames: Vec<String> = latest_file_paths
    .iter()
    .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
    .collect();
  let mut undated_map: HashMap<String, &PathBuf> = HashMap::new();
  let mut basename_map: HashMap<String, &PathBuf> = HashMap::new();
  for (basename, latest) in basenames.iter().zip(latest_file_paths.iter()) {
    basename_map.insert(basename.clone(), latest);
    if basename.contains('_') {
      let undated = basename.splitn(2, '_').nth(1).unwrap_or("").to_string();
      undated_map.insert(undated, latest);
    }
  }
  for file in paths_in {
    let basename = file
      .file_name()
      .unwrap_or_default()
      .to_string_lossy()
      .into_owned();
    if basename == "_index.md" {
      continue;
    }
    if let Some(latest) = basename_map.get(&basename) {
      if !dry_run {
        fs::copy(latest, file)?;
      }
    } else if let Some(latest) = undated_map.get(&basename) {
      if !dry_run {
        fs::copy(latest, file)?;
      }
    }
  }
  Ok(())
}

/// Move/rename according to `name_map` (order-preserving), optionally
/// under `path_prefix`. Existing destinations are removed first
/// (directories recursively; files error, mirroring `shutil.rmtree`).
pub fn rename_files(name_map: &[(String, String)], path_prefix: Option<&str>, dry_run: bool) -> Result<()> {
  for (original, new) in name_map {
    let (original_p, new_p) = match path_prefix {
      Some(prefix) => (
        Path::new(prefix).join(original).to_string_lossy().into_owned(),
        Path::new(prefix).join(new).to_string_lossy().into_owned(),
      ),
      None => (original.clone(), new.clone()),
    };
    if original_p == new_p || !Path::new(&original_p).exists() {
      continue;
    }
    if !dry_run {
      if Path::new(&new_p).exists() {
        // shutil.rmtree semantics: fails on non-directories.
        fs::remove_dir_all(&new_p)?;
      }
      fs::rename(&original_p, &new_p)?;
    }
  }
  Ok(())
}

/// Find files under `src_dir` (matching `pattern`) that share a basename
/// with files under `dest_dir`. Returns (matches, unmatched src paths).
pub fn find_files_with_same_basename(
  src_dir: &Path,
  dest_dir: &Path,
  pattern: &str,
) -> Result<(Vec<(PathBuf, Vec<PathBuf>)>, Vec<String>)> {
  let mut src_paths = glob_paths(src_dir, pattern)?;
  src_paths.sort();
  let mut dest_paths = glob_paths(dest_dir, pattern)?;
  dest_paths.sort();
  let mut by_basename: HashMap<String, Vec<PathBuf>> = HashMap::new();
  for dest in &dest_paths {
    let base = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    by_basename.entry(base).or_default().push(dest.clone());
  }
  let mut matching = Vec::new();
  let mut unmatched = Vec::new();
  for src in &src_paths {
    let base = src.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match by_basename.get(&base) {
      Some(dests) => matching.push((src.clone(), dests.clone())),
      None => unmatched.push(src.to_string_lossy().into_owned()),
    }
  }
  Ok((matching, unmatched))
}

/// If `path_prefix` is a file, return it; otherwise return the first
/// directory entry under its parent whose full path starts with it.
pub fn find_file_with_prefix(path_prefix: &str) -> Option<String> {
  if Path::new(path_prefix).is_file() {
    return Some(path_prefix.to_string());
  }
  let parent = Path::new(path_prefix).parent().unwrap_or(Path::new(""));
  let entries = fs::read_dir(if parent.as_os_str().is_empty() { Path::new(".") } else { parent }).ok()?;
  for entry in entries.flatten() {
    let p = entry.path().to_string_lossy().into_owned();
    if entry.path().is_file() && p.starts_with(path_prefix) {
      return Some(p);
    }
  }
  None
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirTreeEntry {
  pub title: String,
  pub path: String,
  pub key: String,
  pub folder: Option<bool>,
  pub lazy: Option<bool>,
}

fn convert_size(value: f64) -> String {
  // Faithful port of the Python helper (including its always-'B' quirk).
  let kb = 1024.0f64;
  let mb = kb * kb;
  let gb = mb * kb;
  let tb = gb * kb;
  let py_float = |b: f64| -> String {
    if b == b.trunc() && b.abs() < 1e16 {
      format!("{b:.1}")
    } else {
      format!("{b}")
    }
  };
  if value < kb {
    format!("{} B", py_float(value))
  } else if value < mb {
    format!("{:.2} KB", value / kb)
  } else if value < gb {
    format!("{:.2} MB", value / mb)
  } else if value < tb {
    format!("{:.2} GB", value / gb)
  } else {
    format!("{:.2} TB", value / tb)
  }
}

/// Directory listing in the jsTree-ish dict shape of the Python original.
pub fn list_dirtree(rootdir: &Path) -> Vec<DirTreeEntry> {
  let mut all_data = Vec::new();
  let contents = match fs::read_dir(rootdir) {
    Ok(rd) => rd,
    Err(_) => return all_data,
  };
  for entry in contents.flatten() {
    let itempath = entry.path();
    let item = entry.file_name().to_string_lossy().into_owned();
    let key = itempath.to_string_lossy().into_owned();
    if itempath.is_dir() {
      all_data.push(DirTreeEntry {
        title: item,
        path: key.clone(),
        key,
        folder: Some(true),
        lazy: Some(true),
      });
    } else {
      let fsize = fs::metadata(&itempath).map(|m| m.len() as f64).unwrap_or(0.0);
      all_data.push(DirTreeEntry {
        title: format!("{item} [{}]", convert_size(fsize)),
        path: String::new(),
        key,
        folder: None,
        lazy: None,
      });
    }
  }
  all_data
}

/// Guess `"json"`/`"toml"` from a filename's suffix hint, else `None`.
pub fn deduce_format_from_filename(filename: &str) -> Option<&'static str> {
  let hint: String = filename.split('.').skip(1).collect::<Vec<_>>().join(".");
  if hint.contains("json") {
    Some("json")
  } else if hint.contains("toml") {
    Some("toml")
  } else {
    None
  }
}

/// Move `src` to `dst`, falling back to temp-file copy + atomic replace
/// across filesystems (EXDEV).
pub fn move_file_cross_device_safe(src: &str, dst: &str) -> Result<()> {
  let dst_path = Path::new(dst);
  let dst_dir = dst_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
  fs::create_dir_all(dst_dir)?;
  match fs::rename(src, dst) {
    Ok(()) => Ok(()),
    Err(e) if e.raw_os_error() == Some(18) => {
      use std::time::{SystemTime, UNIX_EPOCH};
      let suffix = dst_path.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
      let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
      let tmp_name = format!(".tmp_{nanos}.{}", suffix.trim_start_matches('.'));
      let tmp_path = dst_dir.join(&tmp_name);
      let result = (|| -> Result<()> {
        fs::copy(src, &tmp_path)?;
        fs::rename(&tmp_path, dst)?;
        fs::remove_file(src)?;
        Ok(())
      })();
      if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
      }
      result
    }
    Err(e) => Err(e.into()),
  }
}
