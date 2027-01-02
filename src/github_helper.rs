//! Helpers for managing and pushing website and curation Git/GitHub repositories,
//! plus auditing and upgrading GitHub Actions workflows across repositories.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;

use regex::Regex;

pub const GIT_BASE: &str = "/home/vvasuki/gitland";
pub const MAX_FILE_SIZE_BYTES: u64 = 99 * 1024 * 1024;

pub const DEFAULT_EXCLUDE_NAMES: &[&str] = &[
  "__pycache__",
  ".pytest_cache",
  ".mypy_cache",
  ".ruff_cache",
  ".DS_Store",
  "Thumbs.db",
];
pub const DEFAULT_EXCLUDE_SUFFIXES: &[&str] = &[".pyc", ".pyo"];

pub fn local_group_dir(group: &str) -> &str {
  match group {
    "subhAshita" => "subhashita",
    other => other,
  }
}

pub fn github_org(group: &str) -> &str {
  match group {
    "vvasuki-git" => "vvasuki",
    other => other,
  }
}

pub fn website_repos() -> Vec<(&'static str, &'static [&'static str])> {
  vec![
    ("become-hindu", &["become-hindu.github.io"]),
    ("hindutva", &["hindutva.github.io", "mantra-manuals", "xnews"]),
    ("indic-dict", &["indic-dict.github.io"]),
    ("jyotisham", &["jyotisham.github.io"]),
    ("sanskrit", &["sanskrit.github.io"]),
    ("sanskrit-coders", &["llm-eval", "sanskrit-coders.github.io"]),
    ("subhAshita", &["subhAShita.github.io"]),
    (
      "vishvAsa",
      &[
        "AgamaH",
        "AgamaH_brAhmaH",
        "AgamaH_shaivaH",
        "AgamaH_vaiShNavaH",
        "bhAShAntaram",
        "devaH",
        "dyugangaa",
        "dyumatsyAH",
        "english",
        "epigraphy_AryAvartAdi",
        "epigraphy_dramiDAdi",
        "epigraphy_karNATa",
        "gItam_vaiShNavam",
        "image-pub",
        "jyotiSham",
        "kalpAntaram",
        "kannaDa",
        "kAvyam",
        "mAdhvam",
        "mahAbhAratam",
        "mImAMsA",
        "notes",
        "pALi",
        "purANam",
        "purANam_vaiShNavam",
        "rahaShTippanyaH",
        "rAmAnujIya-kAvyam",
        "rAmAnujIyam",
        "rAmAyaNam",
        "sanskrit",
        "tipiTaka",
        "vedAH",
        "vedAH_Rk",
        "vedAH_sAma",
        "vedAH_yajuH",
        "vishvAsa.github.io",
      ],
    ),
    ("vvasuki-git", &["vvasuki.github.io"]),
    ("xetram", &["xetram.github.io"]),
  ]
}

pub fn reg_repos() -> Vec<(&'static str, &'static [&'static str])> {
  vec![
    (
      "sanskrit-coders",
      &[
        "airaavata",
        "audio_curation",
        "audio_utils",
        "autokey-scripts_sa",
        "chandas",
        "curation_utils",
        "db-interface",
        "diff_san",
        "doc_curation",
        "jetbrains_san",
        "md_curation",
        "rss-feeds",
        "sanskrit_data",
        "tadeva-maNipravALa-ocr",
        "video_curation",
        "vscode_san",
        "xpdf-rtf",
      ],
    ),
    (
      "sanskrit",
      &[
        "ashtadhyayi_com_transforms",
        "raw_etexts",
        "raw_etexts_english",
        "raw_etexts_private",
        "sanskrit-documents-dump",
        "telugu-texts",
        "whatisindia_inscriptions_dump",
      ],
    ),
    ("jyotisham", &["jyotisha"]),
    (
      "subhAshita",
      &[
        "app_pratimAlA",
        "app_pratimAlA_scala",
        "sanskrit-couchdb",
        "subhaashita_py",
      ],
    ),
    (
      "indic-dict",
      &[
        "stardict-sanskrit",
        "stardict-tibetan",
        "stardict-test",
        "stardict-index",
        "stardict-english",
        "stardict-sanskrit-vyAkaraNa",
        "stardict-sanskrit-kAvya",
        "stardict-hindi",
        "stardict-dictionary-updater",
        "stardict-sanskrit-student",
        "stardict-telugu",
        "stardict-malayalam",
        "stardict-pali",
        "stardict-ayurveda",
        "stardict-marathi",
        "stardict-tamil",
        "stardict-gujarati",
        "stardict-oriya",
        "stardict-bengali",
        "stardict-assamese",
        "stardict-panjabi",
        "stardict-sinhala",
        "stardict-prakrit",
        "stardict-kashmiri",
        "stardict-kannada",
        "stardict-divehi",
        "stardict-nepali",
        "stardict-urdu",
        "stardict-indic-update-aur",
        "StarDict-1",
        "SanskritDictionariesInstaller",
        "stardict",
        "jstardict",
        "sanDict",
        "pystardict",
        "dict-tools",
        "dict-curation",
        "dsal-scraper",
        "osx-sanskrit",
      ],
    ),
    (
      "indic-transliteration",
      &[
        "detect.js",
        "font_converter",
        "indic_transliteration_py",
        "indic_transliteration_scala",
        "keyman-keyboards",
        "m17n-db-indic",
        "sanscript.js",
        "sanscript.rust",
        "sanskrit-fonts",
      ],
    ),
    (
      "vvasuki-git",
      &[
        "buildings",
        "furniture",
        "health",
        "html-to-markdown",
        "jananANu",
        "misc-c",
        "misc-perl",
        "misc-python",
        "misc-scala",
        "rahah",
        "rahah-rare",
        "step-install-packages",
        "sysconf",
        "vlc-addons",
      ],
    ),
    (
      "hindu-comm",
      &[
        "bvparishat",
        "mags",
        "mail_stream_advaita-l",
        "mail_stream_indology",
        "samskrita",
        "weblogs",
      ],
    ),
    ("ambuda-org", &["vidyullekha", "vidyut"]),
  ]
}

pub const DEFAULT_ACTION_UPGRADES: &[(&str, &str)] = &[
  (r"actions/checkout@(?:master|v[1-6])", "actions/checkout@v7"),
  (r"actions/setup-python@v[1-6]", "actions/setup-python@v7"),
  (r"actions/setup-node@v[1-6]", "actions/setup-node@v7"),
  (r"actions/setup-java@v[3-5]", "actions/setup-java@v6"),
  (r"actions/github-script@v[1-8]", "actions/github-script@v9"),
  (r"actions/upload-artifact@v[1-6]", "actions/upload-artifact@v7"),
  (
    r"actions/download-artifact@v[1-7]",
    "actions/download-artifact@v8",
  ),
  (
    r"peaceiris/actions-gh-pages@v[1-3]",
    "peaceiris/actions-gh-pages@v4",
  ),
  (r"peaceiris/actions-hugo@v[1-2]", "peaceiris/actions-hugo@v3"),
  (
    r"rlespinasse/github-slug-action@v[1-3](?:\.x|\.\d+)*",
    "rlespinasse/github-slug-action@v4",
  ),
  (
    r"tj-actions/changed-files@v(?:[1-3]?\d|4[0-6])",
    "tj-actions/changed-files@v47",
  ),
  (
    r"gradle/actions/setup-gradle@v[1-5]",
    "gradle/actions/setup-gradle@v6",
  ),
  (
    r"webfactory/ssh-agent@v0\.[0-9]\.\d+",
    "webfactory/ssh-agent@v0.10.0",
  ),
];

fn run_git(repo_path: &Path, args: &[&str]) -> io::Result<Output> {
  Command::new("git")
    .arg("-C")
    .arg(repo_path)
    .args(args)
    .env("GIT_TERMINAL_PROMPT", "0")
    .output()
}

fn run_git_checked(repo_path: &Path, args: &[&str]) -> Result<(), String> {
  let out = run_git(repo_path, args).map_err(|e| format!("git {:?} spawn error: {e}", args))?;
  if !out.status.success() {
    return Err(format!(
      "git {:?} failed: {}",
      args,
      String::from_utf8_lossy(&out.stderr).trim()
    ));
  }
  Ok(())
}

fn run_git_with_pathspec(repo_path: &Path, args: &[&str], paths: &[String]) -> io::Result<Output> {
  let mut child = Command::new("git")
    .arg("-C")
    .arg(repo_path)
    .args(args)
    .arg("--pathspec-from-file=-")
    .arg("--pathspec-file-nul")
    .env("GIT_TERMINAL_PROMPT", "0")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()?;

  if let Some(mut stdin) = child.stdin.take() {
    for p in paths {
      stdin.write_all(p.as_bytes())?;
      stdin.write_all(&[0u8])?;
    }
  }
  child.wait_with_output()
}

pub fn is_git_repo_root(path: &Path) -> bool {
  path.is_dir() && path.join(".git").exists()
}

pub fn is_ignored_junk(rel_path: &str) -> bool {
  let trimmed = rel_path.trim_end_matches('/');
  let p = Path::new(trimmed);
  for comp in p.components() {
    if let std::path::Component::Normal(os_s) = comp {
      if let Some(s) = os_s.to_str() {
        if DEFAULT_EXCLUDE_NAMES.contains(&s) {
          return true;
        }
      }
    }
  }
  if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
    let dot_ext = format!(".{ext}");
    if DEFAULT_EXCLUDE_SUFFIXES.contains(&dot_ext.as_str()) {
      return true;
    }
  }
  false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
  pub xy: String,
  pub path: String,
  pub orig_path: Option<String>,
}

pub fn parse_porcelain_z(raw: &[u8]) -> Vec<StatusEntry> {
  if raw.is_empty() {
    return Vec::new();
  }
  let tokens: Vec<&[u8]> = raw.split(|&b| b == 0).collect();
  let mut entries = Vec::new();
  let mut idx = 0usize;
  while idx < tokens.len() {
    let token = tokens[idx];
    if token.is_empty() {
      idx += 1;
      continue;
    }
    if token.len() < 4 {
      idx += 1;
      continue;
    }
    let xy = String::from_utf8_lossy(&token[..2]).to_string();
    let path = String::from_utf8_lossy(&token[3..]).to_string();
    let is_rename_or_copy = xy.starts_with('R')
      || xy.starts_with('C')
      || xy.chars().nth(1) == Some('R')
      || xy.chars().nth(1) == Some('C');
    let orig_path = if is_rename_or_copy && idx + 1 < tokens.len() {
      let op = String::from_utf8_lossy(tokens[idx + 1]).to_string();
      idx += 2;
      Some(op)
    } else {
      idx += 1;
      None
    };
    entries.push(StatusEntry {
      xy,
      path,
      orig_path,
    });
  }
  entries
}

pub fn get_git_status_entries(
  repo_path: &Path,
  ignore_submodules_dirty: bool,
) -> Result<Vec<StatusEntry>, String> {
  let mut args = vec!["status", "--porcelain=v1", "-z", "-uall"];
  if ignore_submodules_dirty {
    args.push("--ignore-submodules=dirty");
  }
  let out = run_git(repo_path, &args).map_err(|e| format!("git status failed: {e}"))?;
  if !out.status.success() {
    return Err(format!(
      "git status failed: {}",
      String::from_utf8_lossy(&out.stderr).trim()
    ));
  }
  Ok(parse_porcelain_z(&out.stdout))
}

pub fn get_submodule_paths(repo_path: &Path) -> HashSet<String> {
  let mut submodules = HashSet::new();
  let Ok(out) = run_git(repo_path, &["ls-files", "--stage"]) else {
    return submodules;
  };
  if !out.status.success() {
    return submodules;
  }
  let txt = String::from_utf8_lossy(&out.stdout);
  for line in txt.lines() {
    if !line.starts_with("160000 ") {
      continue;
    }
    if let Some((_, path)) = line.split_once('\t') {
      if !path.is_empty() {
        submodules.insert(path.to_string());
      }
    }
  }
  submodules
}

pub fn get_branch_and_remote(repo_path: &Path) -> (Option<String>, Option<String>, Option<String>) {
  let Ok(br) = run_git(repo_path, &["symbolic-ref", "--short", "-q", "HEAD"]) else {
    return (None, None, None);
  };
  if !br.status.success() {
    return (None, None, None);
  }
  let branch = String::from_utf8_lossy(&br.stdout).trim().to_string();
  if branch.is_empty() || branch == "HEAD" {
    return (None, None, None);
  }

  let upstream = run_git(
    repo_path,
    &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
  )
  .ok()
  .filter(|o| o.status.success())
  .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
  .filter(|s| !s.is_empty());

  let key = format!("branch.{branch}.remote");
  let mut remote = run_git(repo_path, &["config", &key])
    .ok()
    .filter(|o| o.status.success())
    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    .filter(|s| !s.is_empty());

  if remote.is_none() {
    if let Some(ref up) = upstream {
      if let Some((r, _)) = up.split_once('/') {
        remote = Some(r.to_string());
      }
    }
  }
  if remote.is_none() {
    if let Ok(rem_out) = run_git(repo_path, &["remote"]) {
      let rems: Vec<String> = String::from_utf8_lossy(&rem_out.stdout)
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
      if rems.iter().any(|r| r == "origin") {
        remote = Some("origin".to_string());
      } else if let Some(first) = rems.into_iter().next() {
        remote = Some(first);
      }
    }
  }

  (Some(branch), remote, upstream)
}

pub fn get_ahead_behind(repo_path: &Path, target_ref: &str) -> Option<(usize, usize)> {
  let range = format!("HEAD...{target_ref}");
  let out = run_git(repo_path, &["rev-list", "--left-right", "--count", &range]).ok()?;
  if !out.status.success() {
    return None;
  }
  let txt = String::from_utf8_lossy(&out.stdout);
  let parts: Vec<&str> = txt.split_whitespace().collect();
  if parts.len() != 2 {
    return None;
  }
  let ahead = parts[0].parse().ok()?;
  let behind = parts[1].parse().ok()?;
  Some((ahead, behind))
}

pub fn get_remote_default_ref(repo_path: &Path, remote: &str, branch: &str) -> Option<String> {
  let r = format!("{remote}/{branch}");
  let out = run_git(repo_path, &["rev-parse", "--verify", "--quiet", &r]).ok()?;
  if out.status.success() {
    Some(r)
  } else {
    None
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
  Clean,
  Updated,
  DryRun,
  Skipped,
  Conflict,
  Error,
}

impl SyncStatus {
  pub fn as_str(&self) -> &'static str {
    match self {
      SyncStatus::Clean => "clean",
      SyncStatus::Updated => "updated",
      SyncStatus::DryRun => "dry_run",
      SyncStatus::Skipped => "skipped",
      SyncStatus::Conflict => "conflict",
      SyncStatus::Error => "error",
    }
  }
}

#[derive(Debug, Clone)]
pub struct RepoSyncResult {
  pub repo_path: PathBuf,
  pub branch: Option<String>,
  pub status: SyncStatus,
  pub committed_files: Vec<String>,
  pub pushed: bool,
  pub rebased: bool,
  pub fast_forwarded: bool,
  pub ahead_before: usize,
  pub behind_before: usize,
  pub ahead_after: usize,
  pub behind_after: usize,
  pub warnings: Vec<String>,
  pub error: Option<String>,
}

impl RepoSyncResult {
  fn new(repo_path: PathBuf) -> Self {
    Self {
      repo_path,
      branch: None,
      status: SyncStatus::Clean,
      committed_files: Vec::new(),
      pushed: false,
      rebased: false,
      fast_forwarded: false,
      ahead_before: 0,
      behind_before: 0,
      ahead_after: 0,
      behind_after: 0,
      warnings: Vec::new(),
      error: None,
    }
  }
}

pub fn get_local_repo_path(group: &str, repo: &str, git_base: &Path) -> PathBuf {
  let local_group = local_group_dir(group);
  let full_path = git_base.join(local_group).join(repo);
  if group == "indic-dict"
    && repo.starts_with("stardict-")
    && repo != "stardict-dictionary-updater"
  {
    let dicts_clone = git_base.join("indic-dict").join("dicts").join(repo);
    if dicts_clone.exists() {
      return dicts_clone;
    }
    let nested = git_base.join("indic-dict").join("stardict").join(repo);
    if nested.exists() || !full_path.exists() {
      return nested;
    }
  }
  full_path
}

fn canonical_or_abs(p: &Path) -> PathBuf {
  fs::canonicalize(p).unwrap_or_else(|_| {
    if p.is_absolute() {
      p.to_path_buf()
    } else {
      std::env::current_dir().unwrap_or_default().join(p)
    }
  })
}

fn abs_clean(p: &Path) -> PathBuf {
  let joined = if p.is_absolute() {
    p.to_path_buf()
  } else {
    std::env::current_dir().unwrap_or_default().join(p)
  };
  let mut out = PathBuf::new();
  for comp in joined.components() {
    match comp {
      std::path::Component::CurDir => {}
      std::path::Component::ParentDir => {
        out.pop();
      }
      other => out.push(other.as_os_str()),
    }
  }
  out
}

fn collect_repo_paths_from_list(
  repo_groups: &[(String, Vec<String>)],
  git_base: &Path,
  groups: Option<&[String]>,
  repos: Option<&[String]>,
  scan_groups: &[&str],
) -> Vec<PathBuf> {
  let group_filter: Option<HashSet<String>> = groups.map(|gs| {
    gs.iter()
      .flat_map(|g| [g.clone(), local_group_dir(g).to_string()])
      .collect()
  });

  let mut candidates: Vec<(String, String, PathBuf)> = Vec::new();
  let mut seen_paths: HashSet<PathBuf> = HashSet::new();

  let mut add_candidate = |group: &str, repo: &str, path: PathBuf| {
    if !is_git_repo_root(&path) {
      return;
    }
    let real = canonical_or_abs(&path);
    if seen_paths.insert(real) {
      candidates.push((group.to_string(), repo.to_string(), path));
    }
  };

  if let Some(raw_filters) = repos {
    for item in raw_filters {
      let item_path = Path::new(item);
      if item.contains(std::path::MAIN_SEPARATOR) && is_git_repo_root(item_path) {
        let abs = abs_clean(item_path);
        let parent = abs
          .parent()
          .and_then(|p| p.file_name())
          .and_then(|s| s.to_str())
          .unwrap_or("")
          .to_string();
        let name = abs
          .file_name()
          .and_then(|s| s.to_str())
          .unwrap_or("")
          .to_string();
        add_candidate(&parent, &name, abs);
      }
    }
  }

  for (group, repo_list) in repo_groups {
    let local_group = local_group_dir(group);
    if let Some(ref gf) = group_filter {
      if !gf.contains(local_group) && !gf.contains(group) {
        continue;
      }
    }
    for repo in repo_list {
      let path = get_local_repo_path(group, repo, git_base);
      add_candidate(local_group, repo, path);
    }
  }

  for scan_group in scan_groups {
    let scan_dir = git_base.join(scan_group);
    let top_group = scan_group.split('/').next().unwrap_or(*scan_group);
    let allowed = group_filter
      .as_ref()
      .map_or(true, |gf| gf.contains(*scan_group) || gf.contains(top_group));
    if scan_dir.is_dir() && allowed {
      if let Ok(rd) = fs::read_dir(&scan_dir) {
        let mut entries: Vec<String> = rd
          .filter_map(|e| e.ok())
          .filter_map(|e| e.file_name().into_string().ok())
          .collect();
        entries.sort();
        for entry in entries {
          let path = scan_dir.join(&entry);
          add_candidate(scan_group, &entry, path);
        }
      }
    }
  }

  if let Some(raw_filters) = repos {
    let filter_set: HashSet<&str> = raw_filters.iter().map(|s| s.as_str()).collect();
    let abs_filter_set: HashSet<PathBuf> =
      raw_filters.iter().map(|x| abs_clean(Path::new(x))).collect();
    let mut filtered = Vec::new();
    for (group, repo, path) in candidates {
      let rel = format!("{group}/{repo}");
      if filter_set.contains(repo.as_str())
        || filter_set.contains(rel.as_str())
        || abs_filter_set.contains(&abs_clean(&path))
      {
        filtered.push(path);
      }
    }
    return filtered;
  }

  candidates.into_iter().map(|(_, _, p)| p).collect()
}

pub fn get_website_repo_paths(
  git_base: &Path,
  groups: Option<&[String]>,
  repos: Option<&[String]>,
  include_vishvasa_scan: bool,
) -> Vec<PathBuf> {
  let repo_groups: Vec<(String, Vec<String>)> = website_repos()
    .into_iter()
    .map(|(g, rs)| (g.to_string(), rs.iter().map(|s| s.to_string()).collect()))
    .collect();
  let scan: &[&str] = if include_vishvasa_scan {
    &["vishvAsa"]
  } else {
    &[]
  };
  collect_repo_paths_from_list(&repo_groups, git_base, groups, repos, scan)
}

pub fn get_all_repo_paths(
  git_base: &Path,
  groups: Option<&[String]>,
  repos: Option<&[String]>,
  include_vishvasa_scan: bool,
  include_vvasuki_git_scan: bool,
) -> Vec<PathBuf> {
  let mut order: Vec<String> = Vec::new();
  let mut map: HashMap<String, Vec<String>> = HashMap::new();
  for src in [website_repos(), reg_repos()] {
    for (group, repo_list) in src {
      let g = group.to_string();
      if !map.contains_key(&g) {
        order.push(g.clone());
        map.insert(g.clone(), Vec::new());
      }
      let list = map.get_mut(&g).unwrap();
      for r in repo_list {
        if !list.iter().any(|x| x == r) {
          list.push(r.to_string());
        }
      }
    }
  }
  let combined: Vec<(String, Vec<String>)> = order
    .into_iter()
    .map(|g| {
      let v = map.remove(&g).unwrap_or_default();
      (g, v)
    })
    .collect();
  let mut scan = Vec::new();
  if include_vishvasa_scan {
    scan.push("vishvAsa");
  }
  if include_vvasuki_git_scan {
    scan.push("vvasuki-git");
  }
  scan.push("hindu-comm/podcasts");
  scan.push("hindu-comm/mail_stream");
  collect_repo_paths_from_list(&combined, git_base, groups, repos, &scan)
}

fn default_commit_message(repo_path: &Path, role: Option<&str>) -> String {
  match role {
    Some("static") => "Update static files".to_string(),
    Some("content") => "Update content".to_string(),
    _ => {
      let base = abs_clean(repo_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo")
        .to_string();
      format!("Update {base}")
    }
  }
}

pub fn is_submodule_synced_with_remote(
  sub_path: &Path,
  parent_repo: Option<&Path>,
  sub_rel_path: Option<&str>,
) -> (bool, Option<String>) {
  if !is_git_repo_root(sub_path) {
    return (true, None);
  }
  let (Some(branch), remote, upstream) = get_branch_and_remote(sub_path) else {
    return (false, Some("detached HEAD".to_string()));
  };
  let target_ref = upstream.or_else(|| {
    remote
      .as_deref()
      .and_then(|rem| get_remote_default_ref(sub_path, rem, &branch))
  });
  let Some(target_ref) = target_ref else {
    return (false, Some("no remote tracking ref".to_string()));
  };
  if let Some((ahead, behind)) = get_ahead_behind(sub_path, &target_ref) {
    if ahead > 0 {
      return (false, Some(format!("ahead by {ahead} commit(s)")));
    }
    if behind > 0 {
      return (
        false,
        Some(format!("behind {target_ref} by {behind} commit(s)")),
      );
    }
  }
  if let (Some(parent), Some(rel)) = (parent_repo, sub_rel_path) {
    let spec = format!("HEAD:{rel}");
    if let (Ok(parent_link), Ok(sub_head)) = (
      run_git(parent, &["rev-parse", &spec]),
      run_git(sub_path, &["rev-parse", "HEAD"]),
    ) {
      if parent_link.status.success() && sub_head.status.success() {
        let p_sha = String::from_utf8_lossy(&parent_link.stdout)
          .trim()
          .to_string();
        let s_sha = String::from_utf8_lossy(&sub_head.stdout).trim().to_string();
        if p_sha != s_sha {
          if let Ok(is_anc) = run_git(sub_path, &["merge-base", "--is-ancestor", &s_sha, &p_sha]) {
            if is_anc.status.success() {
              let p_short: String = p_sha.chars().take(8).collect();
              let s_short: String = s_sha.chars().take(8).collect();
              return (
                false,
                Some(format!(
                  "would rewind parent gitlink from {p_short} to {s_short}"
                )),
              );
            }
          }
        }
      }
    }
  }
  match get_git_status_entries(sub_path, true) {
    Ok(entries) => {
      let real_dirty: Vec<_> = entries
        .into_iter()
        .filter(|e| !(e.xy == "??" && is_ignored_junk(&e.path)))
        .collect();
      if !real_dirty.is_empty() {
        return (false, Some(format!("{} dirty file(s)", real_dirty.len())));
      }
    }
    Err(e) => return (false, Some(e)),
  }
  (true, None)
}

#[derive(Debug, Clone)]
pub struct CommitPushOptions {
  pub commit_message: Option<String>,
  pub role: Option<String>,
  pub dry_run: bool,
  pub fetch: bool,
  pub rebase_if_behind: bool,
  pub one_by_one: bool,
  pub skip_untracked: bool,
  pub blocked_submodules: HashSet<String>,
}

impl Default for CommitPushOptions {
  fn default() -> Self {
    Self {
      commit_message: None,
      role: None,
      dry_run: false,
      fetch: true,
      rebase_if_behind: true,
      one_by_one: false,
      skip_untracked: false,
      blocked_submodules: HashSet::new(),
    }
  }
}

pub fn commit_and_push_repo(repo_path: &Path, opts: &CommitPushOptions) -> RepoSyncResult {
  let mut res = RepoSyncResult::new(abs_clean(repo_path));
  if !is_git_repo_root(repo_path) {
    res.status = SyncStatus::Error;
    res.error = Some("Not a git repository root".to_string());
    return res;
  }

  let (branch, remote, upstream) = get_branch_and_remote(repo_path);
  res.branch = branch.clone();
  let Some(branch) = branch else {
    res.status = SyncStatus::Error;
    res.error = Some("Detached HEAD (refusing to commit/push)".to_string());
    return res;
  };
  let Some(remote) = remote else {
    res.status = SyncStatus::Error;
    res.error = Some(format!("No git remote configured for branch '{branch}'"));
    return res;
  };

  let entries = match get_git_status_entries(repo_path, true) {
    Ok(e) => e,
    Err(e) => {
      res.status = SyncStatus::Error;
      res.error = Some(e);
      return res;
    }
  };

  let has_head = run_git(repo_path, &["rev-parse", "--verify", "--quiet", "HEAD"])
    .map(|o| o.status.success())
    .unwrap_or(false);
  if !has_head && entries.is_empty() {
    res.status = SyncStatus::Clean;
    res
      .warnings
      .push("Empty unborn repository (no commits)".to_string());
    return res;
  }

  let submodule_paths = get_submodule_paths(repo_path);
  let mut blocked_submodules = opts.blocked_submodules.clone();

  let mut to_commit: Vec<String> = Vec::new();
  let mut to_add_files: Vec<String> = Vec::new();
  let mut to_add_deleted: Vec<String> = Vec::new();
  let mut to_remove_ad: Vec<String> = Vec::new();
  let mut has_unmerged = false;
  let mut has_ad_entries = false;

  for entry in entries {
    let xy = entry.xy;
    let path = entry.path;
    if xy.contains('U') || xy == "AA" || xy == "DD" {
      has_unmerged = true;
      res.error = Some(format!("Unmerged conflict entry: {xy} {path}"));
      continue;
    }
    if xy == "AD" {
      has_ad_entries = true;
      res
        .warnings
        .push(format!("Stale AD index entry detected: {path}"));
      to_remove_ad.push(path);
      continue;
    }

    if submodule_paths.contains(&path) {
      if blocked_submodules.contains(&path) {
        res.warnings.push(format!(
          "Skipping submodule gitlink '{path}' (submodule not clean/pushed)"
        ));
        continue;
      }
      let sub_full = repo_path.join(&path);
      if !is_git_repo_root(&sub_full) {
        blocked_submodules.insert(path.clone());
        res
          .warnings
          .push(format!("Skipping uninitialized submodule gitlink '{path}'"));
        continue;
      }
      if !opts.dry_run {
        let (synced, reason) =
          is_submodule_synced_with_remote(&sub_full, Some(repo_path), Some(&path));
        if !synced {
          blocked_submodules.insert(path.clone());
          let r = reason.unwrap_or_else(|| "not synced".to_string());
          res
            .warnings
            .push(format!("Skipping submodule gitlink '{path}' ({r})"));
          continue;
        }
      }
      to_add_files.push(path.clone());
      to_commit.push(path);
      continue;
    }

    if xy == "??" {
      if opts.skip_untracked {
        res.warnings.push(format!(
          "Skipping untracked path (--skip-untracked): {path}"
        ));
        continue;
      }
      if is_ignored_junk(&path) {
        res
          .warnings
          .push(format!("Skipping ignored cache/junk path: {path}"));
        continue;
      }
    }

    let full_item = repo_path.join(&path);
    if let Ok(meta) = fs::symlink_metadata(&full_item) {
      if !meta.file_type().is_symlink() && meta.is_file() && meta.len() > MAX_FILE_SIZE_BYTES {
        res
          .warnings
          .push(format!("Skipping oversized file (>99 MB): {path}"));
        continue;
      }
    }

    let second = xy.chars().nth(1).unwrap_or(' ');
    if xy == "??" {
      to_add_files.push(path.clone());
    } else if second == 'D' {
      to_add_deleted.push(path.clone());
    } else if second != ' ' {
      to_add_files.push(path.clone());
    }

    to_commit.push(path);
    if let Some(orig) = entry.orig_path {
      to_commit.push(orig);
    }
  }

  if has_unmerged {
    res.status = SyncStatus::Conflict;
    return res;
  }

  if opts.fetch {
    match run_git(repo_path, &["fetch", &remote]) {
      Ok(fetch_res) if !fetch_res.status.success() => {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "git fetch {remote} failed: {}",
          String::from_utf8_lossy(&fetch_res.stderr).trim()
        ));
        return res;
      }
      Err(e) => {
        res.status = SyncStatus::Error;
        res.error = Some(format!("git fetch {remote} failed: {e}"));
        return res;
      }
      _ => {}
    }
  }

  let target_ref = upstream.or_else(|| get_remote_default_ref(repo_path, &remote, &branch));
  if let Some(ref tref) = target_ref {
    if let Some((a, b)) = get_ahead_behind(repo_path, tref) {
      res.ahead_before = a;
      res.behind_before = b;
    }
  } else {
    res.warnings.push(format!(
      "No upstream branch for '{branch}'; will push with -u {remote} {branch}"
    ));
  }

  if opts.dry_run {
    res.committed_files = to_commit;
    res.ahead_after = res.ahead_before + usize::from(!res.committed_files.is_empty());
    res.behind_after = res.behind_before;
    if !res.committed_files.is_empty()
      || res.ahead_before > 0
      || res.behind_before > 0
      || target_ref.is_none()
    {
      res.status = SyncStatus::DryRun;
    } else {
      res.status = SyncStatus::Clean;
    }
    return res;
  }

  if !to_remove_ad.is_empty() {
    match run_git_with_pathspec(
      repo_path,
      &["rm", "--cached", "--ignore-unmatch"],
      &to_remove_ad,
    ) {
      Ok(o) if !o.status.success() => {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "git rm --cached failed: {}",
          String::from_utf8_lossy(&o.stderr).trim()
        ));
        return res;
      }
      Err(e) => {
        res.status = SyncStatus::Error;
        res.error = Some(format!("git rm --cached failed: {e}"));
        return res;
      }
      _ => {}
    }
  }

  if !to_add_files.is_empty() {
    match run_git_with_pathspec(repo_path, &["add"], &to_add_files) {
      Ok(o) if !o.status.success() => {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "git add failed: {}",
          String::from_utf8_lossy(&o.stderr).trim()
        ));
        return res;
      }
      Err(e) => {
        res.status = SyncStatus::Error;
        res.error = Some(format!("git add failed: {e}"));
        return res;
      }
      _ => {}
    }
  }

  if !to_add_deleted.is_empty() {
    match run_git_with_pathspec(repo_path, &["add", "-u"], &to_add_deleted) {
      Ok(o) if !o.status.success() => {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "git add -u failed: {}",
          String::from_utf8_lossy(&o.stderr).trim()
        ));
        return res;
      }
      Err(e) => {
        res.status = SyncStatus::Error;
        res.error = Some(format!("git add -u failed: {e}"));
        return res;
      }
      _ => {}
    }
  }

  if !to_commit.is_empty() {
    let diff_staged = run_git(repo_path, &["diff", "--cached", "--quiet"]);
    if matches!(diff_staged, Ok(ref o) if o.status.code() == Some(1)) {
      let msg = opts
        .commit_message
        .clone()
        .unwrap_or_else(|| default_commit_message(repo_path, opts.role.as_deref()));
      match run_git_with_pathspec(repo_path, &["commit", "--only", "-m", &msg], &to_commit) {
        Ok(c) if !c.status.success() => {
          let stderr_txt = String::from_utf8_lossy(&c.stderr).trim().to_string();
          let stdout_txt = String::from_utf8_lossy(&c.stdout).trim().to_string();
          res.status = SyncStatus::Error;
          res.error = Some(format!(
            "git commit failed: {}",
            if !stderr_txt.is_empty() {
              stderr_txt
            } else {
              stdout_txt
            }
          ));
          return res;
        }
        Err(e) => {
          res.status = SyncStatus::Error;
          res.error = Some(format!("git commit failed: {e}"));
          return res;
        }
        _ => {}
      }
      res.committed_files = to_commit;
    }
  }

  let remaining = match get_git_status_entries(repo_path, true) {
    Ok(r) => r,
    Err(e) => {
      res.status = SyncStatus::Error;
      res.error = Some(e);
      return res;
    }
  };
  let dirty_tracked_or_ad: Vec<_> = remaining
    .into_iter()
    .filter(|e| e.xy != "??" && !blocked_submodules.contains(&e.path))
    .collect();

  let ahead = if let Some(ref tref) = target_ref {
    let (mut a, b) = get_ahead_behind(repo_path, tref).unwrap_or((0, 0));
    if b > 0 {
      if !dirty_tracked_or_ad.is_empty() || has_ad_entries {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "Branch is behind {tref} by {b} commit(s) and working tree/index has \
           uncommitted entries ({}); refusing unsafe rebase",
          dirty_tracked_or_ad.len()
        ));
        return res;
      }
      if a == 0 {
        match run_git(repo_path, &["merge", "--ff-only", tref]) {
          Ok(ff) if ff.status.success() => res.fast_forwarded = true,
          Ok(ff) => {
            res.status = SyncStatus::Error;
            res.error = Some(format!(
              "git merge --ff-only {tref} failed: {}",
              String::from_utf8_lossy(&ff.stderr).trim()
            ));
            return res;
          }
          Err(e) => {
            res.status = SyncStatus::Error;
            res.error = Some(format!("git merge --ff-only {tref} failed: {e}"));
            return res;
          }
        }
      } else if opts.rebase_if_behind {
        match run_git(repo_path, &["rebase", tref]) {
          Ok(rb) if rb.status.success() => res.rebased = true,
          Ok(rb) => {
            let _ = run_git(repo_path, &["rebase", "--abort"]);
            let stderr_txt = String::from_utf8_lossy(&rb.stderr).trim().to_string();
            let stdout_txt = String::from_utf8_lossy(&rb.stdout).trim().to_string();
            res.status = SyncStatus::Conflict;
            res.error = Some(format!(
              "git rebase {tref} failed (aborted): {}",
              if !stderr_txt.is_empty() {
                stderr_txt
              } else {
                stdout_txt
              }
            ));
            return res;
          }
          Err(e) => {
            let _ = run_git(repo_path, &["rebase", "--abort"]);
            res.status = SyncStatus::Conflict;
            res.error = Some(format!("git rebase {tref} failed (aborted): {e}"));
            return res;
          }
        }
      } else {
        res.status = SyncStatus::Error;
        res.error = Some(format!(
          "Branch diverged from {tref} (ahead {a}, behind {b}) and --no-rebase was set"
        ));
        return res;
      }
    }
    a = get_ahead_behind(repo_path, tref)
      .map(|(x, _)| x)
      .unwrap_or(0);
    a
  } else {
    1
  };

  if ahead > 0 || target_ref.is_none() {
    if opts.one_by_one && target_ref.is_some() {
      let ok = push_commits_one_by_one(
        repo_path,
        Some(&remote),
        Some(&branch),
        false,
        true,
      );
      if !ok {
        res.status = SyncStatus::Error;
        res.error = Some("push_commits_one_by_one failed".to_string());
        return res;
      }
    } else {
      let push_args: Vec<&str> = if target_ref.is_none() {
        vec!["push", "-u", &remote, &branch]
      } else {
        vec!["push", &remote, &branch]
      };
      match run_git(repo_path, &push_args) {
        Ok(p) if !p.status.success() => {
          res.status = SyncStatus::Error;
          res.error = Some(format!(
            "git push failed: {}",
            String::from_utf8_lossy(&p.stderr).trim()
          ));
          return res;
        }
        Err(e) => {
          res.status = SyncStatus::Error;
          res.error = Some(format!("git push failed: {e}"));
          return res;
        }
        _ => {}
      }
    }
    res.pushed = true;
  }

  if let Some(ref tref) = target_ref {
    if let Some((a, b)) = get_ahead_behind(repo_path, tref) {
      res.ahead_after = a;
      res.behind_after = b;
    }
  } else if res.pushed {
    res.ahead_after = 0;
    res.behind_after = 0;
  }

  if !res.committed_files.is_empty() || res.pushed || res.rebased || res.fast_forwarded {
    res.status = SyncStatus::Updated;
  } else {
    res.status = SyncStatus::Clean;
  }
  res
}

pub fn commit_and_push_website(
  repo_path: &Path,
  commit_message: Option<&str>,
  dry_run: bool,
  fetch: bool,
  rebase_if_behind: bool,
  one_by_one: bool,
  skip_untracked: bool,
  include_themes: bool,
) -> Vec<RepoSyncResult> {
  let mut results = Vec::new();
  let mut blocked_submodules: HashSet<String> = HashSet::new();

  for sub_name in ["static", "content"] {
    let sub_path = repo_path.join(sub_name);
    if is_git_repo_root(&sub_path) {
      let opts = CommitPushOptions {
        commit_message: commit_message.map(str::to_string),
        role: Some(sub_name.to_string()),
        dry_run,
        fetch,
        rebase_if_behind,
        one_by_one,
        skip_untracked,
        blocked_submodules: HashSet::new(),
      };
      let sub_res = commit_and_push_repo(&sub_path, &opts);
      if matches!(sub_res.status, SyncStatus::Error | SyncStatus::Conflict) {
        blocked_submodules.insert(sub_name.to_string());
      }
      results.push(sub_res);
    }
  }

  let theme_rel = format!("themes{}sanskrit-documentation-theme-hugo", std::path::MAIN_SEPARATOR);
  let theme_path = repo_path
    .join("themes")
    .join("sanskrit-documentation-theme-hugo");
  if is_git_repo_root(&theme_path) {
    if include_themes {
      let opts = CommitPushOptions {
        commit_message: commit_message.map(str::to_string),
        role: Some("theme".to_string()),
        dry_run,
        fetch,
        rebase_if_behind,
        one_by_one,
        skip_untracked,
        blocked_submodules: HashSet::new(),
      };
      let theme_res = commit_and_push_repo(&theme_path, &opts);
      if matches!(theme_res.status, SyncStatus::Error | SyncStatus::Conflict) {
        blocked_submodules.insert("themes/sanskrit-documentation-theme-hugo".to_string());
        blocked_submodules.insert(theme_rel);
      }
      results.push(theme_res);
    } else {
      let (synced, _) = is_submodule_synced_with_remote(&theme_path, None, None);
      if !synced {
        blocked_submodules.insert("themes/sanskrit-documentation-theme-hugo".to_string());
        blocked_submodules.insert(theme_rel);
      }
    }
  }

  let parent_opts = CommitPushOptions {
    commit_message: commit_message.map(str::to_string),
    role: Some("site".to_string()),
    dry_run,
    fetch,
    rebase_if_behind,
    one_by_one,
    skip_untracked,
    blocked_submodules,
  };
  results.push(commit_and_push_repo(repo_path, &parent_opts));
  results
}

fn prefetch_repos(paths: &[PathBuf], include_themes: bool, max_workers: usize) -> HashSet<PathBuf> {
  let mut targets: Vec<PathBuf> = Vec::new();
  let mut seen: HashSet<PathBuf> = HashSet::new();
  let mut sub_names: Vec<PathBuf> = vec![PathBuf::from("static"), PathBuf::from("content")];
  if include_themes {
    sub_names.push(PathBuf::from("themes").join("sanskrit-documentation-theme-hugo"));
  }

  for repo_path in paths {
    for sub in &sub_names {
      let candidate = repo_path.join(sub);
      if is_git_repo_root(&candidate) {
        let real = canonical_or_abs(&candidate);
        if seen.insert(real) {
          targets.push(candidate);
        }
      }
    }
    if is_git_repo_root(repo_path) {
      let real = canonical_or_abs(repo_path);
      if seen.insert(real) {
        targets.push(repo_path.clone());
      }
    }
  }

  let succeeded = Mutex::new(HashSet::new());
  let queue = Mutex::new(targets.into_iter());
  let workers = max_workers.max(1);

  std::thread::scope(|s| {
    for _ in 0..workers {
      s.spawn(|| loop {
        let next = {
          let mut q = queue.lock().unwrap();
          q.next()
        };
        let Some(p) = next else { break };
        let (Some(_branch), Some(remote), _) = get_branch_and_remote(&p) else {
          continue;
        };
        if let Ok(o) = run_git(&p, &["fetch", &remote]) {
          if o.status.success() {
            let real = canonical_or_abs(&p);
            succeeded.lock().unwrap().insert(real);
          }
        }
      });
    }
  });

  succeeded.into_inner().unwrap()
}

fn push_repo_list(
  paths: &[PathBuf],
  commit_message: Option<&str>,
  dry_run: bool,
  fetch: bool,
  rebase_if_behind: bool,
  one_by_one: bool,
  skip_untracked: bool,
  include_themes: bool,
) -> Vec<RepoSyncResult> {
  let prefetched = if fetch {
    prefetch_repos(paths, include_themes, 8)
  } else {
    HashSet::new()
  };

  let mut all_results = Vec::new();
  for repo_path in paths {
    let mut sub_candidates = vec![
      repo_path.join("static"),
      repo_path.join("content"),
      repo_path.clone(),
    ];
    if include_themes {
      sub_candidates.push(
        repo_path
          .join("themes")
          .join("sanskrit-documentation-theme-hugo"),
      );
    }
    let all_prefetched = fetch
      && sub_candidates
        .iter()
        .all(|p| !is_git_repo_root(p) || prefetched.contains(&canonical_or_abs(p)));

    all_results.extend(commit_and_push_website(
      repo_path,
      commit_message,
      dry_run,
      fetch && !all_prefetched,
      rebase_if_behind,
      one_by_one,
      skip_untracked,
      include_themes,
    ));
  }
  all_results
}

pub fn push_all_websites(
  git_base: &Path,
  groups: Option<&[String]>,
  repos: Option<&[String]>,
  commit_message: Option<&str>,
  dry_run: bool,
  fetch: bool,
  rebase_if_behind: bool,
  one_by_one: bool,
  skip_untracked: bool,
  include_themes: bool,
) -> Vec<RepoSyncResult> {
  let paths = get_website_repo_paths(git_base, groups, repos, true);
  push_repo_list(
    &paths,
    commit_message,
    dry_run,
    fetch,
    rebase_if_behind,
    one_by_one,
    skip_untracked,
    include_themes,
  )
}

pub fn push_all_repos(
  git_base: &Path,
  groups: Option<&[String]>,
  repos: Option<&[String]>,
  commit_message: Option<&str>,
  dry_run: bool,
  fetch: bool,
  rebase_if_behind: bool,
  one_by_one: bool,
  skip_untracked: bool,
  include_themes: bool,
) -> Vec<RepoSyncResult> {
  let paths = get_all_repo_paths(git_base, groups, repos, true, true);
  push_repo_list(
    &paths,
    commit_message,
    dry_run,
    fetch,
    rebase_if_behind,
    one_by_one,
    skip_untracked,
    include_themes,
  )
}

fn rel_display(path: &Path, git_base: &Path) -> String {
  path
    .strip_prefix(git_base)
    .map(|p| p.display().to_string())
    .unwrap_or_else(|_| path.display().to_string())
}

pub fn format_sync_summary(results: &[RepoSyncResult], git_base: &Path) -> String {
  let mut lines = Vec::new();
  let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
  for r in results {
    *counts.entry(r.status.as_str()).or_insert(0) += 1;
    if r.status == SyncStatus::Clean && r.warnings.is_empty() {
      continue;
    }
    let rel = rel_display(&r.repo_path, git_base);
    let br = r.branch.as_deref().unwrap_or("DETACHED");
    let mut parts = vec![format!("[{}] {} ({})", r.status.as_str(), rel, br)];
    if !r.committed_files.is_empty() {
      let verb = if r.status == SyncStatus::DryRun {
        "would commit"
      } else {
        "committed"
      };
      parts.push(format!("{verb} {} path(s)", r.committed_files.len()));
    }
    if r.fast_forwarded {
      parts.push("fast-forwarded".to_string());
    }
    if r.rebased {
      parts.push("rebased".to_string());
    }
    if r.pushed {
      parts.push("pushed".to_string());
    } else if r.status == SyncStatus::DryRun && (r.ahead_after > 0 || r.behind_before > 0) {
      parts.push(format!(
        "ahead={}->{}, behind={}",
        r.ahead_before, r.ahead_after, r.behind_before
      ));
    }
    if let Some(ref err) = r.error {
      parts.push(format!("ERROR: {err}"));
    }
    lines.push(parts.join(" - "));
    for w in &r.warnings {
      lines.push(format!("    warn: {w}"));
    }
  }
  let counts_str: Vec<String> = counts.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
  let header = format!("Summary: {}", counts_str.join(", "));
  if lines.is_empty() {
    header
  } else {
    format!("{header}\n{}", lines.join("\n"))
  }
}

pub fn push_commits_one_by_one(
  repo_path: &Path,
  remote_name: Option<&str>,
  branch_name: Option<&str>,
  dry_run: bool,
  no_confirm: bool,
) -> bool {
  if !repo_path.is_dir() {
    eprintln!("ERROR: Provided path '{}' is not a valid directory.", repo_path.display());
    return false;
  }
  let val = run_git(repo_path, &["rev-parse", "--is-inside-work-tree"]);
  if !matches!(val, Ok(ref o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
  {
    eprintln!(
      "ERROR: Provided path '{}' is not a Git repository or submodule.",
      repo_path.display()
    );
    return false;
  }

  let branch = if let Some(b) = branch_name {
    b.to_string()
  } else {
    match run_git(repo_path, &["rev-parse", "--abbrev-ref", "HEAD"]) {
      Ok(o) if o.status.success() => {
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if s.is_empty() || s == "HEAD" {
          eprintln!("ERROR: Could not determine current branch or repository is in a detached HEAD state.");
          return false;
        }
        s
      }
      _ => {
        eprintln!("ERROR: Could not determine current branch.");
        return false;
      }
    }
  };

  let remote = if let Some(r) = remote_name {
    r.to_string()
  } else {
    let key = format!("branch.{branch}.remote");
    run_git(repo_path, &["config", &key])
      .ok()
      .filter(|o| o.status.success())
      .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
      .filter(|s| !s.is_empty())
      .unwrap_or_else(|| "origin".to_string())
  };

  println!("Target: Pushing to branch '{branch}' on remote '{remote}'");
  let _ = run_git(repo_path, &["fetch", &remote]);

  let remote_branch_ref = format!("{remote}/{branch}");
  let range = format!("{remote_branch_ref}..{branch}");
  let commit_hashes: Vec<String> = match run_git(repo_path, &["rev-list", &range]) {
    Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
      .lines()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .rev()
      .collect(),
    _ => run_git(repo_path, &["rev-list", "--reverse", &branch])
      .ok()
      .filter(|o| o.status.success())
      .map(|o| {
        String::from_utf8_lossy(&o.stdout)
          .lines()
          .map(|s| s.trim().to_string())
          .filter(|s| !s.is_empty())
          .collect()
      })
      .unwrap_or_default(),
  };

  if commit_hashes.is_empty() {
    println!("Branch '{branch}' is up to date with '{remote_branch_ref}'. Nothing to push.");
    return true;
  }

  let total = commit_hashes.len();
  println!("Found {total} pending commit(s).");
  let stdin = io::stdin();

  for (i, hash) in commit_hashes.iter().enumerate() {
    let msg = run_git(repo_path, &["log", "-1", "--pretty=%s", hash])
      .ok()
      .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
      .unwrap_or_default();
    let short: String = hash.chars().take(12).collect();
    println!("({}/{}) Commit: {} - {}", i + 1, total, short, msg);
    let refspec = format!("{hash}:{branch}");
    if dry_run {
      println!("  [DRY RUN] Would execute: git push {remote} {refspec}");
      continue;
    }
    if !no_confirm {
      print!("  Push this commit? [Y/n/q] ");
      let _ = io::stdout().flush();
      let mut line = String::new();
      if stdin.lock().read_line(&mut line).is_err() {
        return false;
      }
      let ans = line.trim().to_lowercase();
      if ans == "q" {
        return false;
      }
      if ans == "n" || (!ans.is_empty() && ans != "y") {
        continue;
      }
    }
    match run_git(repo_path, &["push", &remote, &refspec]) {
      Ok(o) if o.status.success() => {}
      Ok(o) => {
        eprintln!(
          "ERROR: Failed to push commit {short}: {}",
          String::from_utf8_lossy(&o.stderr).trim()
        );
        return false;
      }
      Err(e) => {
        eprintln!("ERROR: Failed to push commit {short}: {e}");
        return false;
      }
    }
  }
  println!("All pending commits have been pushed successfully.");
  true
}

pub fn force_site_rebuild(git_base: &Path) -> i32 {
  let mut rc = 0;
  for repo_path in get_website_repo_paths(git_base, None, None, true) {
    if let Err(e) = run_git_checked(
      &repo_path,
      &["commit", "--allow-empty", "-m", "Force rebuild of site"],
    ) {
      eprintln!("ERROR in {}: {e}", repo_path.display());
      rc = 1;
    }
  }
  rc
}

pub fn run_command_in_submodule_repos(
  command: &str,
  sub_dirs: Option<&[String]>,
  git_base: &Path,
) -> i32 {
  let mut rc = 0;
  let Ok(groups_rd) = fs::read_dir(git_base) else {
    return 1;
  };
  let mut groups: Vec<PathBuf> = groups_rd
    .filter_map(|e| e.ok())
    .map(|e| e.path())
    .filter(|p| p.is_dir())
    .collect();
  groups.sort();

  for group_path in groups {
    let Ok(sub_rd) = fs::read_dir(&group_path) else {
      continue;
    };
    let mut subs: Vec<PathBuf> = sub_rd
      .filter_map(|e| e.ok())
      .map(|e| e.path())
      .filter(|p| p.is_dir())
      .collect();
    subs.sort();
    for repo_path in subs {
      if let Some(filter) = sub_dirs {
        let name = repo_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !filter.iter().any(|x| x == name) {
          continue;
        }
      }
      if !repo_path.join(".gitmodules").exists() {
        continue;
      }
      println!("Processing {}", repo_path.display());
      let status = Command::new("bash")
        .arg("-c")
        .arg(command)
        .current_dir(&repo_path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .status();
      match status {
        Ok(s) if s.success() => {}
        Ok(s) => {
          eprintln!("Command failed ({s}) in {}", repo_path.display());
          rc = 1;
        }
        Err(e) => {
          eprintln!("Command spawn failed in {}: {e}", repo_path.display());
          rc = 1;
        }
      }
    }
  }
  rc
}

pub fn pull_all(sub_dirs: Option<&[String]>, git_base: &Path) -> i32 {
  run_command_in_submodule_repos("git pull --recurse-submodules", sub_dirs, git_base)
}

pub fn fsck_all(sub_dirs: Option<&[String]>, git_base: &Path) -> i32 {
  run_command_in_submodule_repos("git fsck", sub_dirs, git_base)
}

// ---------- Workflow auditing & upgrading ----------

#[derive(Debug, Default, Clone)]
pub struct WorkflowAuditReport {
  pub repo_count: usize,
  pub workflow_file_count: usize,
  pub action_counts: BTreeMap<String, usize>,
  pub hugo_version_counts: BTreeMap<String, usize>,
  pub outdated_files: BTreeMap<PathBuf, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowUpgradeStatus {
  Clean,
  DryRun,
  Updated,
  Pushed,
  Skipped,
  Error,
}

impl WorkflowUpgradeStatus {
  pub fn as_str(&self) -> &'static str {
    match self {
      WorkflowUpgradeStatus::Clean => "clean",
      WorkflowUpgradeStatus::DryRun => "dry_run",
      WorkflowUpgradeStatus::Updated => "updated",
      WorkflowUpgradeStatus::Pushed => "pushed",
      WorkflowUpgradeStatus::Skipped => "skipped",
      WorkflowUpgradeStatus::Error => "error",
    }
  }
}

#[derive(Debug, Clone)]
pub struct WorkflowUpgradeResult {
  pub repo_path: PathBuf,
  pub branch: Option<String>,
  pub status: WorkflowUpgradeStatus,
  pub changed_files: Vec<String>,
  pub changes: Vec<String>,
  pub commit_sha: Option<String>,
  pub error: Option<String>,
}

fn iter_workflow_files(repo_dir: &Path) -> Vec<PathBuf> {
  let wf_dir = repo_dir.join(".github").join("workflows");
  if !wf_dir.is_dir() {
    return Vec::new();
  }
  let mut files: Vec<PathBuf> = fs::read_dir(&wf_dir)
    .ok()
    .into_iter()
    .flatten()
    .filter_map(|e| e.ok())
    .map(|e| e.path())
    .filter(|p| {
      p.is_file()
        && matches!(
          p.extension().and_then(|e| e.to_str()),
          Some("yml" | "yaml")
        )
    })
    .collect();
  files.sort();
  files
}

fn group_workflow_repo_dirs(repo_paths: &[PathBuf]) -> Vec<Vec<PathBuf>> {
  let mut groups = Vec::new();
  let mut seen: HashSet<PathBuf> = HashSet::new();
  for repo_path in repo_paths {
    let mut site_dirs = Vec::new();
    for sub in [Some("static"), Some("content"), None] {
      let d = match sub {
        Some(s) => repo_path.join(s),
        None => repo_path.clone(),
      };
      if !is_git_repo_root(&d) {
        continue;
      }
      let real = canonical_or_abs(&d);
      if seen.contains(&real) {
        continue;
      }
      if !iter_workflow_files(&d).is_empty() {
        seen.insert(real);
        site_dirs.push(d);
      }
    }
    if !site_dirs.is_empty() {
      groups.push(site_dirs);
    }
  }
  groups
}

pub fn transform_workflow_text(
  text: &str,
  action_upgrades: &[(&str, &str)],
  hugo_version: Option<&str>,
  replacements: &[(String, String)],
) -> (String, Vec<String>) {
  let uses_re = Regex::new(r"^([ \t]*-?[ \t]*uses:[ \t]*)(\S+)(.*)$").unwrap();
  let hugo_re =
    Regex::new(r#"^([ \t]*hugo-version:[ \t]*["']?)([0-9]+\.[0-9]+\.[0-9]+)(["']?.*)$"#).unwrap();
  let compiled: Vec<(Regex, &str)> = action_upgrades
    .iter()
    .map(|(pat, repl)| (Regex::new(&format!("^(?:{pat})$")).unwrap(), *repl))
    .collect();

  let mut changes = Vec::new();
  let mut out = String::with_capacity(text.len());

  for piece in text.split_inclusive('\n') {
    let (body_raw, eol) = if let Some(b) = piece.strip_suffix("\r\n") {
      (b, "\r\n")
    } else if let Some(b) = piece.strip_suffix('\n') {
      (b, "\n")
    } else {
      (piece, "")
    };
    let mut body = body_raw.to_string();
    let stripped = body.trim_start();
    if !stripped.starts_with('#') {
      if let Some(caps) = uses_re.captures(&body) {
        let prefix = &caps[1];
        let action = &caps[2];
        let suffix = &caps[3];
        let mut new_action = action.to_string();
        for (re, repl) in &compiled {
          if re.is_match(&new_action) {
            new_action = (*repl).to_string();
            break;
          }
        }
        if new_action != action {
          changes.push(format!("{action} -> {new_action}"));
          body = format!("{prefix}{new_action}{suffix}");
        }
      } else if let Some(hv) = hugo_version {
        if let Some(caps) = hugo_re.captures(&body) {
          let prefix = &caps[1];
          let old_ver = &caps[2];
          let suffix = &caps[3];
          if old_ver != hv {
            changes.push(format!("hugo-version {old_ver} -> {hv}"));
            body = format!("{prefix}{hv}{suffix}");
          }
        }
      }

      for (old_s, new_s) in replacements {
        if !old_s.is_empty() && body.contains(old_s.as_str()) {
          body = body.replace(old_s.as_str(), new_s.as_str());
          changes.push(format!("{old_s} -> {new_s}"));
        }
      }
    }
    out.push_str(&body);
    out.push_str(eol);
  }

  (out, changes)
}

pub fn audit_workflows(
  repo_paths: &[PathBuf],
  action_upgrades: &[(&str, &str)],
  hugo_version: Option<&str>,
  replacements: &[(String, String)],
) -> WorkflowAuditReport {
  let uses_re = Regex::new(r"^([ \t]*-?[ \t]*uses:[ \t]*)(\S+)(.*)$").unwrap();
  let hugo_re =
    Regex::new(r#"^([ \t]*hugo-version:[ \t]*["']?)([0-9]+\.[0-9]+\.[0-9]+)(["']?.*)$"#).unwrap();

  let mut report = WorkflowAuditReport::default();
  for site_dirs in group_workflow_repo_dirs(repo_paths) {
    for repo_dir in site_dirs {
      report.repo_count += 1;
      for wf_path in iter_workflow_files(&repo_dir) {
        report.workflow_file_count += 1;
        let txt = fs::read_to_string(&wf_path).unwrap_or_default();
        for line in txt.lines() {
          if line.trim_start().starts_with('#') {
            continue;
          }
          if let Some(caps) = uses_re.captures(line) {
            *report
              .action_counts
              .entry(caps[2].to_string())
              .or_insert(0) += 1;
          }
          if let Some(caps) = hugo_re.captures(line) {
            *report
              .hugo_version_counts
              .entry(caps[2].to_string())
              .or_insert(0) += 1;
          }
        }
        let (new_txt, changes) =
          transform_workflow_text(&txt, action_upgrades, hugo_version, replacements);
        if new_txt != txt {
          report.outdated_files.insert(wf_path, changes);
        }
      }
    }
  }
  report
}

pub fn format_workflow_audit(report: &WorkflowAuditReport, git_base: &Path) -> String {
  let mut lines = vec![format!(
    "Workflow audit: repos={}, files={}, outdated={}",
    report.repo_count,
    report.workflow_file_count,
    report.outdated_files.len()
  )];
  if !report.action_counts.is_empty() {
    lines.push("Actions:".to_string());
    for (act, cnt) in &report.action_counts {
      lines.push(format!("  {cnt:4}  {act}"));
    }
  }
  if !report.hugo_version_counts.is_empty() {
    lines.push("Hugo versions:".to_string());
    for (ver, cnt) in &report.hugo_version_counts {
      lines.push(format!("  {cnt:4}  {ver}"));
    }
  }
  if !report.outdated_files.is_empty() {
    lines.push("Outdated workflow files:".to_string());
    for (path, changes) in &report.outdated_files {
      let rel = rel_display(path, git_base);
      let mut uniq = Vec::new();
      for c in changes {
        if !uniq.contains(c) {
          uniq.push(c.clone());
        }
      }
      lines.push(format!("  {rel}: {}", uniq.join(", ")));
    }
  }
  lines.join("\n")
}

fn upgrade_workflow_repo_dir(
  repo_dir: &Path,
  action_upgrades: &[(&str, &str)],
  hugo_version: Option<&str>,
  replacements: &[(String, String)],
  apply: bool,
  push: bool,
  fetch: bool,
  allow_ahead: bool,
  commit_message: Option<&str>,
) -> WorkflowUpgradeResult {
  let (branch, remote, upstream) = get_branch_and_remote(repo_dir);
  let mut res = WorkflowUpgradeResult {
    repo_path: repo_dir.to_path_buf(),
    branch: branch.clone(),
    status: WorkflowUpgradeStatus::Clean,
    changed_files: Vec::new(),
    changes: Vec::new(),
    commit_sha: None,
    error: None,
  };

  let mut planned: Vec<(PathBuf, String, Vec<String>)> = Vec::new();
  for wf_path in iter_workflow_files(repo_dir) {
    let Ok(txt) = fs::read_to_string(&wf_path) else {
      continue;
    };
    let (new_txt, changes) =
      transform_workflow_text(&txt, action_upgrades, hugo_version, replacements);
    if new_txt != txt {
      planned.push((wf_path, new_txt, changes));
    }
  }

  if planned.is_empty() {
    res.status = WorkflowUpgradeStatus::Clean;
    return res;
  }

  res.changed_files = planned
    .iter()
    .map(|(p, _, _)| {
      p.strip_prefix(repo_dir)
        .unwrap_or(p)
        .display()
        .to_string()
    })
    .collect();
  for (_, _, ch) in &planned {
    res.changes.extend(ch.clone());
  }

  if !apply {
    res.status = WorkflowUpgradeStatus::DryRun;
    return res;
  }

  if push {
    let (Some(branch_s), Some(remote_s)) = (branch.as_deref(), remote.as_deref()) else {
      res.status = SyncStatus_to_wf_err(&mut res, "Detached HEAD or missing remote");
      return res;
    };
    if let Ok(st) = run_git(repo_dir, &["status", "--porcelain", "--", ".github/workflows"]) {
      if !String::from_utf8_lossy(&st.stdout).trim().is_empty() {
        res.status = SyncStatus_to_wf_err(
          &mut res,
          "Uncommitted changes already exist under .github/workflows",
        );
        return res;
      }
    }
    if fetch {
      match run_git(repo_dir, &["fetch", remote_s, branch_s]) {
        Ok(f) if !f.status.success() => {
          let err = format!(
            "git fetch {remote_s} {branch_s} failed: {}",
            String::from_utf8_lossy(&f.stderr).trim()
          );
          res.status = SyncStatus_to_wf_err(&mut res, &err);
          return res;
        }
        Err(e) => {
          let err = format!("git fetch failed: {e}");
          res.status = SyncStatus_to_wf_err(&mut res, &err);
          return res;
        }
        _ => {}
      }
    }
    let target_ref =
      upstream.or_else(|| get_remote_default_ref(repo_dir, remote_s, branch_s));
    if let Some(ref tref) = target_ref {
      if let Some((ahead, behind)) = get_ahead_behind(repo_dir, tref) {
        if ahead > 0 && !allow_ahead {
          let err = format!(
            "Branch is ahead of {tref} by {ahead} commit(s); pass --allow-ahead to push"
          );
          res.status = SyncStatus_to_wf_err(&mut res, &err);
          return res;
        }
        if behind > 0 {
          match get_git_status_entries(repo_dir, true) {
            Ok(entries) => {
              let dirty_tracked: Vec<_> = entries.into_iter().filter(|e| e.xy != "??").collect();
              if !dirty_tracked.is_empty() {
                let err = format!(
                  "Behind {tref} by {behind} commit(s) with dirty tracked files"
                );
                res.status = SyncStatus_to_wf_err(&mut res, &err);
                return res;
              }
            }
            Err(e) => {
              res.status = SyncStatus_to_wf_err(&mut res, &e);
              return res;
            }
          }
          match run_git(repo_dir, &["merge", "--ff-only", tref]) {
            Ok(ff) if ff.status.success() => {}
            Ok(ff) => {
              let err = format!(
                "git merge --ff-only {tref} failed: {}",
                String::from_utf8_lossy(&ff.stderr).trim()
              );
              res.status = SyncStatus_to_wf_err(&mut res, &err);
              return res;
            }
            Err(e) => {
              res.status = SyncStatus_to_wf_err(&mut res, &format!("merge failed: {e}"));
              return res;
            }
          }
        }
      }
    }
  }

  for (wf_path, new_txt, _) in &planned {
    if let Err(e) = fs::write(wf_path, new_txt) {
      res.status = SyncStatus_to_wf_err(&mut res, &format!("write failed: {e}"));
      return res;
    }
  }

  if !push {
    res.status = WorkflowUpgradeStatus::Updated;
    return res;
  }

  let msg = commit_message.map(str::to_string).unwrap_or_else(|| {
    if let Some(hv) = hugo_version {
      if action_upgrades.is_empty() {
        return format!("Upgrade Hugo to {hv} in GitHub Actions workflows");
      }
    }
    "Upgrade GitHub Actions workflows".to_string()
  });

  match run_git_with_pathspec(repo_dir, &["commit", "--only", "-m", &msg], &res.changed_files) {
    Ok(c) if c.status.success() => {}
    Ok(c) => {
      let stderr_txt = String::from_utf8_lossy(&c.stderr).trim().to_string();
      let stdout_txt = String::from_utf8_lossy(&c.stdout).trim().to_string();
      let err = format!(
        "git commit failed: {}",
        if !stderr_txt.is_empty() {
          stderr_txt
        } else {
          stdout_txt
        }
      );
      res.status = SyncStatus_to_wf_err(&mut res, &err);
      return res;
    }
    Err(e) => {
      res.status = SyncStatus_to_wf_err(&mut res, &format!("git commit failed: {e}"));
      return res;
    }
  }

  let (branch_s, remote_s) = (branch.as_deref().unwrap(), remote.as_deref().unwrap());
  match run_git(repo_dir, &["push", remote_s, branch_s]) {
    Ok(p) if p.status.success() => {}
    Ok(p) => {
      let err = format!(
        "git push failed: {}",
        String::from_utf8_lossy(&p.stderr).trim()
      );
      res.status = SyncStatus_to_wf_err(&mut res, &err);
      return res;
    }
    Err(e) => {
      res.status = SyncStatus_to_wf_err(&mut res, &format!("git push failed: {e}"));
      return res;
    }
  }

  res.commit_sha = run_git(repo_dir, &["rev-parse", "--short", "HEAD"])
    .ok()
    .filter(|o| o.status.success())
    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
  res.status = WorkflowUpgradeStatus::Pushed;
  res
}

#[allow(non_snake_case)]
fn SyncStatus_to_wf_err(res: &mut WorkflowUpgradeResult, msg: &str) -> WorkflowUpgradeStatus {
  res.error = Some(msg.to_string());
  WorkflowUpgradeStatus::Error
}

pub fn upgrade_workflows(
  repo_paths: &[PathBuf],
  action_upgrades: &[(&str, &str)],
  hugo_version: Option<&str>,
  replacements: &[(String, String)],
  apply: bool,
  push: bool,
  fetch: bool,
  allow_ahead: bool,
  commit_message: Option<&str>,
  max_workers: usize,
) -> Vec<WorkflowUpgradeResult> {
  let site_groups = group_workflow_repo_dirs(repo_paths);
  let process_group = |dirs: Vec<PathBuf>| -> Vec<WorkflowUpgradeResult> {
    dirs
      .into_iter()
      .map(|d| {
        upgrade_workflow_repo_dir(
          &d,
          action_upgrades,
          hugo_version,
          replacements,
          apply,
          push,
          fetch,
          allow_ahead,
          commit_message,
        )
      })
      .collect()
  };

  if max_workers <= 1 || site_groups.len() <= 1 {
    return site_groups.into_iter().flat_map(process_group).collect();
  }

  let indexed: Vec<(usize, Vec<PathBuf>)> = site_groups.into_iter().enumerate().collect();
  let total = indexed.len();
  let queue = Mutex::new(indexed.into_iter());
  let out: Mutex<Vec<(usize, Vec<WorkflowUpgradeResult>)>> = Mutex::new(Vec::with_capacity(total));
  let n_workers = max_workers.min(total).max(1);

  std::thread::scope(|s| {
    for _ in 0..n_workers {
      s.spawn(|| loop {
        let next = {
          let mut q = queue.lock().unwrap();
          q.next()
        };
        let Some((idx, grp)) = next else { break };
        let res = process_group(grp);
        out.lock().unwrap().push((idx, res));
      });
    }
  });

  let mut collected = out.into_inner().unwrap();
  collected.sort_by_key(|(idx, _)| *idx);
  collected.into_iter().flat_map(|(_, v)| v).collect()
}

pub fn format_workflow_upgrade_summary(results: &[WorkflowUpgradeResult], git_base: &Path) -> String {
  let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
  let mut lines = Vec::new();
  for r in results {
    *counts.entry(r.status.as_str()).or_insert(0) += 1;
    if r.status == WorkflowUpgradeStatus::Clean {
      continue;
    }
    let rel = rel_display(&r.repo_path, git_base);
    let br = r.branch.as_deref().unwrap_or("DETACHED");
    let mut uniq = Vec::new();
    for c in &r.changes {
      if !uniq.contains(c) {
        uniq.push(c.clone());
      }
    }
    let extra = r
      .commit_sha
      .as_ref()
      .map(|s| format!(" ({s})"))
      .unwrap_or_default();
    if let Some(ref err) = r.error {
      lines.push(format!("  [{}] {rel} ({br}): ERROR: {err}", r.status.as_str()));
    } else {
      lines.push(format!(
        "  [{}] {rel} ({br}){extra}: {} file(s) [{}]",
        r.status.as_str(),
        r.changed_files.len(),
        uniq.join(", ")
      ));
    }
  }
  let counts_str: Vec<String> = counts.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
  let header = format!("Summary: {}", counts_str.join(", "));
  if lines.is_empty() {
    header
  } else {
    format!("{header}\n{}", lines.join("\n"))
  }
}

// ---------- Theme submodule rollout ----------

pub const DEFAULT_THEME_SUBMODULE_PATH: &str = "themes/sanskrit-documentation-theme-hugo";
pub const DEFAULT_CANONICAL_THEME_SUBPATH: &str = "vishvAsa/notes/themes/sanskrit-documentation-theme-hugo";
pub const DEFAULT_HUGO_SPOT_CHECK_SITES: &[&str] = &[
  "rahaShTippanyaH",
  "mImAMsA",
  "mahAbhAratam",
  "vedAH_Rk",
  "vedAH_yajuH",
  "purANam_vaiShNavam",
  "jyotisham.github.io",
  "sanskrit.github.io",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HugoCheckMode {
  Default,
  All,
  None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeUpdateStatus {
  Clean,
  DryRun,
  Updated,
  Pushed,
  Skipped,
  Error,
}

impl ThemeUpdateStatus {
  pub fn as_str(&self) -> &'static str {
    match self {
      ThemeUpdateStatus::Clean => "clean",
      ThemeUpdateStatus::DryRun => "dry_run",
      ThemeUpdateStatus::Updated => "updated",
      ThemeUpdateStatus::Pushed => "pushed",
      ThemeUpdateStatus::Skipped => "skipped",
      ThemeUpdateStatus::Error => "error",
    }
  }
}

#[derive(Debug, Clone)]
pub struct ThemeUpdateOptions {
  pub theme_subpath: String,
  pub target: Option<String>,
  pub canonical_theme_dir: Option<PathBuf>,
  pub apply: bool,
  pub push: bool,
  pub fetch: bool,
  pub allow_ahead: bool,
  pub hugo_check: HugoCheckMode,
  pub commit_message: Option<String>,
  pub max_workers: usize,
}

impl Default for ThemeUpdateOptions {
  fn default() -> Self {
    Self {
      theme_subpath: DEFAULT_THEME_SUBMODULE_PATH.to_string(),
      target: None,
      canonical_theme_dir: None,
      apply: false,
      push: false,
      fetch: true,
      allow_ahead: false,
      hugo_check: HugoCheckMode::Default,
      commit_message: None,
      max_workers: 4,
    }
  }
}

#[derive(Debug, Clone)]
pub struct ThemeUpdateResult {
  pub repo_path: PathBuf,
  pub branch: Option<String>,
  pub status: ThemeUpdateStatus,
  pub old_sha: Option<String>,
  pub target_sha: Option<String>,
  pub fast_forwarded_parent: bool,
  pub hugo_checked: bool,
  pub commit_sha: Option<String>,
  pub warnings: Vec<String>,
  pub error: Option<String>,
}

struct TempHugoDest {
  path: PathBuf,
}

impl TempHugoDest {
  fn new(site_name: &str) -> Result<Self, String> {
    let base = if Path::new("/tmp/opencode").is_dir() {
      PathBuf::from("/tmp/opencode")
    } else {
      std::env::temp_dir()
    };
    let nanos = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_nanos())
      .unwrap_or(0);
    let safe_name: String = site_name
      .chars()
      .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
      .collect();
    let path = base.join(format!("hugo_check_{safe_name}_{}_{}", std::process::id(), nanos));
    fs::create_dir_all(&path).map_err(|e| format!("Failed to create temp hugo dir {}: {e}", path.display()))?;
    Ok(Self { path })
  }
}

impl Drop for TempHugoDest {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.path);
  }
}

fn parse_gitlink_sha(repo_path: &Path, sub_rel: &str) -> Option<String> {
  let out = run_git(repo_path, &["ls-files", "--stage", "--", sub_rel]).ok()?;
  if !out.status.success() {
    return None;
  }
  let txt = String::from_utf8_lossy(&out.stdout);
  for line in txt.lines() {
    if !line.starts_with("160000 ") {
      continue;
    }
    let meta = line.split('\t').next().unwrap_or("");
    let mut parts = meta.split_whitespace();
    let _mode = parts.next();
    if let Some(oid) = parts.next() {
      return Some(oid.to_string());
    }
  }
  None
}

fn rev_parse_commit(repo_path: &Path, rev: &str) -> Option<String> {
  let spec = format!("{rev}^{{commit}}");
  let out = run_git(repo_path, &["rev-parse", "--verify", "--quiet", &spec]).ok()?;
  if out.status.success() {
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !sha.is_empty() {
      return Some(sha);
    }
  }
  None
}

fn get_staged_paths(repo_path: &Path) -> Result<Vec<String>, String> {
  let out = run_git(repo_path, &["diff", "--cached", "--name-only"])
    .map_err(|e| format!("git diff --cached failed: {e}"))?;
  if !out.status.success() {
    return Err(format!(
      "git diff --cached failed: {}",
      String::from_utf8_lossy(&out.stderr).trim()
    ));
  }
  Ok(
    String::from_utf8_lossy(&out.stdout)
      .lines()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .collect(),
  )
}

pub fn resolve_theme_target(
  git_base: &Path,
  opts: &ThemeUpdateOptions,
) -> Result<String, String> {
  let canonical = opts
    .canonical_theme_dir
    .clone()
    .unwrap_or_else(|| git_base.join(DEFAULT_CANONICAL_THEME_SUBPATH));

  if let Some(ref target) = opts.target {
    if is_git_repo_root(&canonical) {
      if let Some(sha) = rev_parse_commit(&canonical, target) {
        return Ok(sha);
      }
    }
    return Ok(target.clone());
  }

  if !is_git_repo_root(&canonical) {
    return Err(format!(
      "Canonical theme checkout not found at {}; pass --target <sha>",
      canonical.display()
    ));
  }
  let dirty = get_git_status_entries(&canonical, true)?;
  let real_dirty: Vec<_> = dirty
    .into_iter()
    .filter(|e| !(e.xy == "??" && is_ignored_junk(&e.path)))
    .collect();
  if !real_dirty.is_empty() {
    return Err(format!(
      "Canonical theme checkout {} has {} uncommitted change(s); commit and push first or pass --target",
      canonical.display(),
      real_dirty.len()
    ));
  }
  if opts.fetch {
    let (branch, remote, upstream) = get_branch_and_remote(&canonical);
    if let (Some(br), Some(rem)) = (branch.as_deref(), remote.as_deref()) {
      let _ = run_git(&canonical, &["fetch", rem, br]);
      let tref = upstream.or_else(|| get_remote_default_ref(&canonical, rem, br));
      if let Some(ref tr) = tref {
        if let Some((ahead, _behind)) = get_ahead_behind(&canonical, tr) {
          if ahead > 0 {
            return Err(format!(
              "Canonical theme checkout {} is ahead of {tr} by {ahead} commit(s); push first",
              canonical.display()
            ));
          }
        }
      }
    }
  }
  rev_parse_commit(&canonical, "HEAD")
    .ok_or_else(|| format!("Failed to resolve HEAD in {}", canonical.display()))
}

fn should_hugo_check(repo_path: &Path, mode: HugoCheckMode) -> bool {
  match mode {
    HugoCheckMode::All => true,
    HugoCheckMode::None => false,
    HugoCheckMode::Default => {
      let name = repo_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
      DEFAULT_HUGO_SPOT_CHECK_SITES.contains(&name)
    }
  }
}

fn run_hugo_spot_check(repo_path: &Path, hugo_lock: &Mutex<()>) -> Result<(), String> {
  let site_name = repo_path
    .file_name()
    .and_then(|s| s.to_str())
    .unwrap_or("site");
  let _guard = hugo_lock.lock().unwrap();
  let dest = TempHugoDest::new(site_name)?;
  let out = Command::new("hugo")
    .arg("--source")
    .arg(repo_path)
    .arg("--destination")
    .arg(&dest.path)
    .output()
    .map_err(|e| format!("Failed to spawn hugo: {e}"))?;
  if !out.status.success() {
    let stderr_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout_txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let msg = if !stderr_txt.is_empty() { stderr_txt } else { stdout_txt };
    return Err(format!("hugo build failed: {msg}"));
  }
  Ok(())
}

fn theme_err(res: &mut ThemeUpdateResult, msg: String) -> ThemeUpdateStatus {
  res.error = Some(msg);
  ThemeUpdateStatus::Error
}

fn update_theme_submodule_in_site(
  repo_path: &Path,
  target_ref_or_sha: &str,
  opts: &ThemeUpdateOptions,
  hugo_lock: &Mutex<()>,
) -> ThemeUpdateResult {
  let theme_dir = repo_path.join(&opts.theme_subpath);
  let mut res = ThemeUpdateResult {
    repo_path: repo_path.to_path_buf(),
    branch: None,
    status: ThemeUpdateStatus::Clean,
    old_sha: None,
    target_sha: None,
    fast_forwarded_parent: false,
    hugo_checked: false,
    commit_sha: None,
    warnings: Vec::new(),
    error: None,
  };

  if !is_git_repo_root(repo_path) || !is_git_repo_root(&theme_dir) {
    res.status = ThemeUpdateStatus::Skipped;
    return res;
  }

  let (branch, remote, upstream) = get_branch_and_remote(repo_path);
  res.branch = branch.clone();
  let Some(branch_s) = branch.as_deref() else {
    res.status = theme_err(&mut res, "Parent repo is in detached HEAD state".to_string());
    return res;
  };
  let Some(remote_s) = remote.as_deref() else {
    res.status = theme_err(&mut res, format!("No remote configured for branch '{branch_s}'"));
    return res;
  };

  match get_staged_paths(repo_path) {
    Ok(staged) if !staged.is_empty() => {
      res.status = theme_err(
        &mut res,
        format!("Parent repo has staged changes ({}); refusing to commit", staged.join(", ")),
      );
      return res;
    }
    Err(e) => {
      res.status = theme_err(&mut res, e);
      return res;
    }
    _ => {}
  }

  match get_git_status_entries(&theme_dir, true) {
    Ok(entries) => {
      let dirty: Vec<_> = entries
        .into_iter()
        .filter(|e| !(e.xy == "??" && is_ignored_junk(&e.path)))
        .collect();
      if !dirty.is_empty() {
        res.status = theme_err(
          &mut res,
          format!("Theme submodule has {} dirty file(s)", dirty.len()),
        );
        return res;
      }
    }
    Err(e) => {
      res.status = theme_err(&mut res, format!("Theme submodule status failed: {e}"));
      return res;
    }
  }

  let sub_remote = get_branch_and_remote(&theme_dir)
    .1
    .unwrap_or_else(|| "origin".to_string());

  if opts.fetch {
    if let Err(e) = run_git_checked(repo_path, &["fetch", remote_s]) {
      res.status = theme_err(&mut res, e);
      return res;
    }
    if let Err(e) = run_git_checked(&theme_dir, &["fetch", &sub_remote, "master"]) {
      if let Err(e2) = run_git_checked(&theme_dir, &["fetch", &sub_remote]) {
        res.status = theme_err(&mut res, format!("{e}; fallback fetch failed: {e2}"));
        return res;
      }
    }
  }

  let Some(target_sha) = rev_parse_commit(&theme_dir, target_ref_or_sha) else {
    res.status = theme_err(
      &mut res,
      format!("Target '{target_ref_or_sha}' not found in theme submodule"),
    );
    return res;
  };
  res.target_sha = Some(target_sha.clone());

  let sub_head = rev_parse_commit(&theme_dir, "HEAD");
  let gitlink_sha = parse_gitlink_sha(repo_path, &opts.theme_subpath);
  res.old_sha = gitlink_sha.clone().or_else(|| sub_head.clone());

  let target_ref = upstream.or_else(|| get_remote_default_ref(repo_path, remote_s, branch_s));
  let (ahead, behind) = target_ref
    .as_deref()
    .and_then(|tr| get_ahead_behind(repo_path, tr))
    .unwrap_or((0, 0));

  let sub_matches = sub_head.as_deref() == Some(target_sha.as_str());
  let gitlink_matches = gitlink_sha.as_deref() == Some(target_sha.as_str());
  if sub_matches && gitlink_matches && ahead == 0 && behind == 0 {
    res.status = ThemeUpdateStatus::Clean;
    return res;
  }
  if sub_matches && gitlink_matches && behind == 0 && (ahead == 0 || !opts.push) {
    if ahead > 0 {
      res
        .warnings
        .push(format!("Already at target; parent is ahead by {ahead} commit(s)"));
    }
    res.status = ThemeUpdateStatus::Clean;
    return res;
  }

  if ahead > 0 && !opts.allow_ahead {
    res.status = theme_err(
      &mut res,
      format!(
        "Parent branch is ahead of {} by {ahead} commit(s); pass --allow-ahead",
        target_ref.as_deref().unwrap_or("upstream")
      ),
    );
    return res;
  }

  if !opts.apply && !opts.push {
    if behind > 0 {
      res
        .warnings
        .push(format!("parent behind by {behind} commit(s); would fast-forward"));
    }
    if sub_matches && !gitlink_matches {
      res
        .warnings
        .push("submodule HEAD already at target; parent gitlink needs commit".to_string());
    }
    res.status = ThemeUpdateStatus::DryRun;
    return res;
  }

  if behind > 0 {
    let Some(ref tref) = target_ref else {
      res.status = theme_err(&mut res, "Parent behind upstream without target ref".to_string());
      return res;
    };
    let parent_entries = match get_git_status_entries(repo_path, true) {
      Ok(e) => e,
      Err(e) => {
        res.status = theme_err(&mut res, e);
        return res;
      }
    };
    let sub_paths = get_submodule_paths(repo_path);
    let blockers: Vec<String> = parent_entries
      .into_iter()
      .filter(|e| {
        if e.xy == "AD" {
          return true;
        }
        if e.xy == "??" {
          return false;
        }
        !sub_paths.contains(e.path.trim_end_matches('/'))
      })
      .map(|e| format!("{} {}", e.xy, e.path))
      .collect();
    if !blockers.is_empty() {
      res.status = theme_err(
        &mut res,
        format!(
          "Parent is behind {tref} by {behind} commit(s) with dirty tracked files: {}",
          blockers.join(", ")
        ),
      );
      return res;
    }
    if let Err(e) = run_git_checked(repo_path, &["merge", "--ff-only", tref]) {
      res.status = theme_err(&mut res, e);
      return res;
    }
    res.fast_forwarded_parent = true;
  }

  let post_ff_gitlink = parse_gitlink_sha(repo_path, &opts.theme_subpath);
  let post_ff_sub_head = rev_parse_commit(&theme_dir, "HEAD");
  if post_ff_sub_head.as_deref() != Some(target_sha.as_str()) {
    let (sub_branch, _, _) = get_branch_and_remote(&theme_dir);
    if sub_branch.is_none() {
      let has_master = run_git(&theme_dir, &["rev-parse", "--verify", "--quiet", "refs/heads/master"])
        .map(|o| o.status.success())
        .unwrap_or(false);
      if has_master {
        if let Err(e) = run_git_checked(&theme_dir, &["checkout", "master"]) {
          res.status = theme_err(&mut res, e);
          return res;
        }
      } else if let Err(e) = run_git_checked(&theme_dir, &["checkout", "-B", "master", &target_sha]) {
        res.status = theme_err(&mut res, e);
        return res;
      }
    }
    if let Err(e) = run_git_checked(&theme_dir, &["merge", "--ff-only", &target_sha]) {
      res.status = theme_err(&mut res, e);
      return res;
    }
  }

  let needs_commit = run_git(
    repo_path,
    &["diff", "--name-only", "--", &opts.theme_subpath],
  )
  .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
  .unwrap_or(post_ff_gitlink.as_deref() != Some(target_sha.as_str()));

  if !needs_commit {
    if opts.push {
      let (ahead_now, _) = target_ref
        .as_deref()
        .and_then(|tr| get_ahead_behind(repo_path, tr))
        .unwrap_or((0, 0));
      if ahead_now > 0 {
        if let Err(e) = run_git_checked(repo_path, &["push", remote_s, branch_s]) {
          res.status = theme_err(&mut res, e);
          return res;
        }
        res.commit_sha = rev_parse_commit(repo_path, "HEAD");
        res.status = ThemeUpdateStatus::Pushed;
        return res;
      }
    }
    res.status = ThemeUpdateStatus::Clean;
    return res;
  }

  if should_hugo_check(repo_path, opts.hugo_check) {
    if let Err(e) = run_hugo_spot_check(repo_path, hugo_lock) {
      res.status = theme_err(&mut res, e);
      return res;
    }
    res.hugo_checked = true;
  }

  let short_sha: String = target_sha.chars().take(7).collect();
  let msg = opts
    .commit_message
    .clone()
    .unwrap_or_else(|| format!("Update theme submodule to {short_sha}"));
  match run_git_with_pathspec(
    repo_path,
    &["commit", "--only", "-m", &msg],
    &[opts.theme_subpath.clone()],
  ) {
    Ok(c) if c.status.success() => {}
    Ok(c) => {
      let stderr_txt = String::from_utf8_lossy(&c.stderr).trim().to_string();
      let stdout_txt = String::from_utf8_lossy(&c.stdout).trim().to_string();
      let err = if !stderr_txt.is_empty() { stderr_txt } else { stdout_txt };
      res.status = theme_err(&mut res, format!("git commit --only failed: {err}"));
      return res;
    }
    Err(e) => {
      res.status = theme_err(&mut res, format!("git commit --only spawn failed: {e}"));
      return res;
    }
  }

  res.commit_sha = rev_parse_commit(repo_path, "HEAD");

  if !opts.push {
    res.status = ThemeUpdateStatus::Updated;
    return res;
  }

  if let Err(e) = run_git_checked(repo_path, &["push", remote_s, branch_s]) {
    res.status = theme_err(&mut res, e);
    return res;
  }
  res.status = ThemeUpdateStatus::Pushed;
  res
}

pub fn update_theme_submodules(
  git_base: &Path,
  repo_paths: &[PathBuf],
  opts: &ThemeUpdateOptions,
) -> Vec<ThemeUpdateResult> {
  let target_ref_or_sha = match resolve_theme_target(git_base, opts) {
    Ok(t) => t,
    Err(e) => {
      return repo_paths
        .iter()
        .map(|p| ThemeUpdateResult {
          repo_path: p.clone(),
          branch: None,
          status: ThemeUpdateStatus::Error,
          old_sha: None,
          target_sha: None,
          fast_forwarded_parent: false,
          hugo_checked: false,
          commit_sha: None,
          warnings: Vec::new(),
          error: Some(e.clone()),
        })
        .collect();
    }
  };

  let hugo_lock = Mutex::new(());
  let max_workers = opts.max_workers.max(1);
  if max_workers <= 1 || repo_paths.len() <= 1 {
    return repo_paths
      .iter()
      .map(|p| update_theme_submodule_in_site(p, &target_ref_or_sha, opts, &hugo_lock))
      .collect();
  }

  let indexed: Vec<(usize, PathBuf)> = repo_paths.iter().cloned().enumerate().collect();
  let total = indexed.len();
  let queue = Mutex::new(indexed.into_iter());
  let out: Mutex<Vec<(usize, ThemeUpdateResult)>> = Mutex::new(Vec::with_capacity(total));
  let n_workers = max_workers.min(total).max(1);

  std::thread::scope(|s| {
    for _ in 0..n_workers {
      s.spawn(|| loop {
        let next = {
          let mut q = queue.lock().unwrap();
          q.next()
        };
        let Some((idx, path)) = next else { break };
        let res = update_theme_submodule_in_site(&path, &target_ref_or_sha, opts, &hugo_lock);
        out.lock().unwrap().push((idx, res));
      });
    }
  });

  let mut collected = out.into_inner().unwrap();
  collected.sort_by_key(|(idx, _)| *idx);
  collected.into_iter().map(|(_, r)| r).collect()
}

pub fn format_theme_update_summary(results: &[ThemeUpdateResult], git_base: &Path) -> String {
  let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
  let mut lines = Vec::new();
  for r in results {
    *counts.entry(r.status.as_str()).or_insert(0) += 1;
    if (r.status == ThemeUpdateStatus::Clean || r.status == ThemeUpdateStatus::Skipped)
      && r.warnings.is_empty()
    {
      continue;
    }
    let rel = rel_display(&r.repo_path, git_base);
    let br = r.branch.as_deref().unwrap_or("DETACHED");
    let old_s = r
      .old_sha
      .as_deref()
      .map(|s| s.chars().take(7).collect::<String>())
      .unwrap_or_else(|| "?".to_string());
    let tgt_s = r
      .target_sha
      .as_deref()
      .map(|s| s.chars().take(7).collect::<String>())
      .unwrap_or_else(|| "?".to_string());
    let mut extras = Vec::new();
    if r.fast_forwarded_parent {
      extras.push("ff-parent".to_string());
    }
    if r.hugo_checked {
      extras.push("hugo-ok".to_string());
    }
    if let Some(ref csha) = r.commit_sha {
      let short: String = csha.chars().take(7).collect();
      extras.push(format!("commit={short}"));
    }
    let extra_str = if extras.is_empty() {
      String::new()
    } else {
      format!(" [{}]", extras.join(", "))
    };
    if let Some(ref err) = r.error {
      lines.push(format!(
        "  [{}] {rel} ({br}): ERROR: {err}",
        r.status.as_str()
      ));
    } else {
      lines.push(format!(
        "  [{}] {rel} ({br}) {old_s} -> {tgt_s}{extra_str}",
        r.status.as_str()
      ));
    }
    for w in &r.warnings {
      lines.push(format!("    warn: {w}"));
    }
  }
  let counts_str: Vec<String> = counts.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
  let header = format!("Summary: {}", counts_str.join(", "));
  if lines.is_empty() {
    header
  } else {
    format!("{header}\n{}", lines.join("\n"))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::atomic::{AtomicU64, Ordering};

  static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

  struct TempDir {
    path: PathBuf,
  }

  impl TempDir {
    fn new(prefix: &str) -> Self {
      let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
      let path = std::env::temp_dir().join(format!(
        "curation_utils_{prefix}_{}_{}",
        std::process::id(),
        seq
      ));
      let _ = fs::remove_dir_all(&path);
      fs::create_dir_all(&path).unwrap();
      Self { path }
    }
  }

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.path);
    }
  }

  fn git_exec(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
      .args(["-c", "protocol.file.allow=always", "-C"])
      .arg(cwd)
      .args(args)
      .env("GIT_AUTHOR_NAME", "Test User")
      .env("GIT_AUTHOR_EMAIL", "test@example.com")
      .env("GIT_COMMITTER_NAME", "Test User")
      .env("GIT_COMMITTER_EMAIL", "test@example.com")
      .env("GIT_CONFIG_GLOBAL", "/dev/null")
      .env("GIT_CONFIG_NOSYSTEM", "1")
      .env("GIT_TERMINAL_PROMPT", "0")
      .output()
      .unwrap();
    assert!(
      out.status.success(),
      "git {:?} failed in {:?}:\nstdout: {}\nstderr: {}",
      args,
      cwd,
      String::from_utf8_lossy(&out.stdout),
      String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
  }

  fn init_repo_with_remote(root: &Path, name: &str, branch: &str) -> (PathBuf, PathBuf) {
    let bare = root.join(format!("{name}.git"));
    fs::create_dir_all(&bare).unwrap();
    git_exec(&bare, &["init", "--bare", "-b", branch]);

    let work = root.join(name);
    git_exec(
      root,
      &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
    );
    git_exec(&work, &["config", "core.excludesfile", "/dev/null"]);
    git_exec(&work, &["config", "user.name", "Test User"]);
    git_exec(&work, &["config", "user.email", "test@example.com"]);
    git_exec(&work, &["checkout", "-B", branch]);
    fs::write(work.join("README.md"), format!("# {name}\n")).unwrap();
    git_exec(&work, &["add", "README.md"]);
    git_exec(&work, &["commit", "-m", "Initial commit"]);
    git_exec(&work, &["push", "-u", "origin", branch]);
    (work, bare)
  }

  #[test]
  fn test_website_with_submodules_dry_run_and_push() {
    let tmp = TempDir::new("submod");
    let (static_seed, static_bare) = init_repo_with_remote(&tmp.path, "site_static", "static_files");
    let (_content_seed, content_bare) = init_repo_with_remote(&tmp.path, "site_content", "content");
    let (site_work, site_bare) = init_repo_with_remote(&tmp.path, "site_master", "master");

    git_exec(
      &site_work,
      &[
        "submodule",
        "add",
        "-b",
        "static_files",
        static_bare.to_str().unwrap(),
        "static",
      ],
    );
    git_exec(
      &site_work,
      &[
        "submodule",
        "add",
        "-b",
        "content",
        content_bare.to_str().unwrap(),
        "content",
      ],
    );
    git_exec(
      &site_work.join("static"),
      &["config", "core.excludesfile", "/dev/null"],
    );
    git_exec(
      &site_work.join("static"),
      &["config", "user.name", "Test User"],
    );
    git_exec(
      &site_work.join("static"),
      &["config", "user.email", "test@example.com"],
    );
    git_exec(
      &site_work.join("content"),
      &["config", "core.excludesfile", "/dev/null"],
    );
    git_exec(
      &site_work.join("content"),
      &["config", "user.name", "Test User"],
    );
    git_exec(
      &site_work.join("content"),
      &["config", "user.email", "test@example.com"],
    );
    git_exec(&site_work, &["commit", "-m", "Add submodules"]);
    git_exec(&site_work, &["push", "origin", "master"]);

    fs::write(site_work.join("static").join("a.md"), "static text\n").unwrap();
    fs::write(site_work.join("content").join("b.md"), "content text\n").unwrap();
    let cache_dir = site_work.join("content").join("pkg").join("__pycache__");
    fs::create_dir_all(&cache_dir).unwrap();
    fs::write(cache_dir.join("mod.cpython-312.pyc"), [0u8, 1u8]).unwrap();

    let dry_results = commit_and_push_website(&site_work, None, true, true, true, false, false, false);
    assert_eq!(
      dry_results.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![SyncStatus::DryRun, SyncStatus::DryRun, SyncStatus::Clean]
    );
    assert!(dry_results[1].warnings.iter().any(|w| w.contains("__pycache__")));
    assert_eq!(
      git_exec(&site_work.join("static"), &["rev-parse", "HEAD"]),
      git_exec(&static_seed, &["rev-parse", "HEAD"])
    );

    let results = commit_and_push_website(&site_work, None, false, true, true, false, false, false);
    assert_eq!(
      results.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![SyncStatus::Updated, SyncStatus::Updated, SyncStatus::Updated]
    );
    assert!(results.iter().all(|r| r.pushed));

    let tracked_content = git_exec(&site_work.join("content"), &["ls-files"]);
    assert!(tracked_content.contains("b.md"));
    assert!(!tracked_content.contains("__pycache__"));

    assert_eq!(
      git_exec(&site_work.join("static"), &["rev-parse", "HEAD"]),
      git_exec(&static_bare, &["rev-parse", "static_files"])
    );
    assert_eq!(
      git_exec(&site_work.join("content"), &["rev-parse", "HEAD"]),
      git_exec(&content_bare, &["rev-parse", "content"])
    );
    assert_eq!(
      git_exec(&site_work, &["rev-parse", "HEAD"]),
      git_exec(&site_bare, &["rev-parse", "master"])
    );
    assert_eq!(
      git_exec(&site_work, &["status", "--porcelain", "--ignore-submodules=dirty"]),
      ""
    );
  }

  #[test]
  fn test_commit_and_push_repo_rebases_when_diverged() {
    let tmp = TempDir::new("rebase");
    let (work1, bare) = init_repo_with_remote(&tmp.path, "repo1", "content");

    let work2 = tmp.path.join("repo2");
    git_exec(
      &tmp.path,
      &["clone", "-b", "content", bare.to_str().unwrap(), work2.to_str().unwrap()],
    );
    fs::write(work2.join("remote_file.md"), "from remote\n").unwrap();
    git_exec(&work2, &["add", "remote_file.md"]);
    git_exec(&work2, &["commit", "-m", "Remote commit"]);
    git_exec(&work2, &["push", "origin", "content"]);

    fs::write(work1.join("site_file.md"), "from site\n").unwrap();
    let res = commit_and_push_repo(
      &work1,
      &CommitPushOptions {
        commit_message: Some("Site commit".to_string()),
        ..Default::default()
      },
    );
    assert_eq!(res.status, SyncStatus::Updated);
    assert!(res.rebased);
    assert!(res.pushed);
    assert_eq!(
      git_exec(&work1, &["rev-parse", "HEAD"]),
      git_exec(&bare, &["rev-parse", "content"])
    );
  }

  #[test]
  fn test_commit_and_push_repo_aborts_conflicting_rebase() {
    let tmp = TempDir::new("conflict");
    let (work1, bare) = init_repo_with_remote(&tmp.path, "repo1", "content");

    let work2 = tmp.path.join("repo2");
    git_exec(
      &tmp.path,
      &["clone", "-b", "content", bare.to_str().unwrap(), work2.to_str().unwrap()],
    );
    fs::write(work2.join("README.md"), "remote change\n").unwrap();
    git_exec(&work2, &["add", "README.md"]);
    git_exec(&work2, &["commit", "-m", "Remote edit"]);
    git_exec(&work2, &["push", "origin", "content"]);

    fs::write(work1.join("README.md"), "local conflicting change\n").unwrap();
    let res = commit_and_push_repo(&work1, &CommitPushOptions::default());
    assert_eq!(res.status, SyncStatus::Conflict);
    assert!(!work1.join(".git").join("rebase-merge").exists());
  }

  #[test]
  fn test_detached_head_refuses_push() {
    let tmp = TempDir::new("detached");
    let (work, _) = init_repo_with_remote(&tmp.path, "detached", "master");
    let head_sha = git_exec(&work, &["rev-parse", "HEAD"]);
    git_exec(&work, &["checkout", &head_sha]);

    let res = commit_and_push_repo(&work, &CommitPushOptions::default());
    assert_eq!(res.status, SyncStatus::Error);
    assert!(res.error.unwrap_or_default().contains("Detached HEAD"));
  }

  #[test]
  fn test_get_website_repo_paths_and_filter() {
    let tmp = TempDir::new("webpaths");
    let subh_path = tmp.path.join("subhashita").join("subhAShita.github.io");
    fs::create_dir_all(&subh_path).unwrap();
    git_exec(&subh_path, &["init", "-q"]);

    let extra_site = tmp.path.join("vishvAsa").join("new_site");
    fs::create_dir_all(&extra_site).unwrap();
    git_exec(&extra_site, &["init", "-q"]);

    let paths = get_website_repo_paths(&tmp.path, None, None, true);
    assert!(paths.contains(&subh_path));
    assert!(paths.contains(&extra_site));

    let filtered = get_website_repo_paths(&tmp.path, None, Some(&["new_site".to_string()]), true);
    assert_eq!(filtered, vec![extra_site]);
  }

  #[test]
  fn test_get_all_repo_paths_includes_doc_curation_and_dicts() {
    let tmp = TempDir::new("allpaths");
    let doc_cur = tmp.path.join("sanskrit-coders").join("doc_curation");
    fs::create_dir_all(&doc_cur).unwrap();
    git_exec(&doc_cur, &["init", "-q"]);

    let dicts_repo = tmp.path.join("indic-dict").join("dicts").join("stardict-sanskrit");
    fs::create_dir_all(&dicts_repo).unwrap();
    git_exec(&dicts_repo, &["init", "-q"]);

    let site_repo = tmp.path.join("vishvAsa").join("notes");
    fs::create_dir_all(&site_repo).unwrap();
    git_exec(&site_repo, &["init", "-q"]);

    let vvasuki_extra = tmp.path.join("vvasuki-git").join("extra_repo");
    fs::create_dir_all(&vvasuki_extra).unwrap();
    git_exec(&vvasuki_extra, &["init", "-q"]);

    let all_paths = get_all_repo_paths(&tmp.path, None, None, true, true);
    assert!(all_paths.contains(&doc_cur));
    assert!(all_paths.contains(&dicts_repo));
    assert!(all_paths.contains(&site_repo));
    assert!(all_paths.contains(&vvasuki_extra));
    assert!(!get_website_repo_paths(&tmp.path, None, None, true).contains(&doc_cur));
  }

  #[test]
  fn test_staged_and_unstaged_deleted_directories() {
    let tmp = TempDir::new("deldirs");
    let (work, bare) = init_repo_with_remote(&tmp.path, "delrepo", "content");
    fs::create_dir_all(work.join("dir_staged")).unwrap();
    fs::write(work.join("dir_staged").join("a.md"), "a\n").unwrap();
    fs::create_dir_all(work.join("dir_unstaged")).unwrap();
    fs::write(work.join("dir_unstaged").join("b.md"), "b\n").unwrap();
    git_exec(&work, &["add", "dir_staged", "dir_unstaged"]);
    git_exec(&work, &["commit", "-m", "Add dirs"]);
    git_exec(&work, &["push", "origin", "content"]);

    git_exec(&work, &["rm", "-r", "dir_staged"]);
    fs::remove_dir_all(work.join("dir_unstaged")).unwrap();

    let res = commit_and_push_repo(
      &work,
      &CommitPushOptions {
        commit_message: Some("Delete dirs".to_string()),
        ..Default::default()
      },
    );
    assert_eq!(res.status, SyncStatus::Updated);
    assert!(res.pushed);
    assert_eq!(git_exec(&work, &["status", "--porcelain"]), "");
    assert_eq!(
      git_exec(&work, &["rev-parse", "HEAD"]),
      git_exec(&bare, &["rev-parse", "content"])
    );
  }

  #[test]
  fn test_refuses_behind_or_rewinding_submodule_gitlink() {
    let tmp = TempDir::new("rewind");
    let (sub_work, sub_bare) = init_repo_with_remote(&tmp.path, "sub", "master");
    let (parent_work, _) = init_repo_with_remote(&tmp.path, "parent", "master");
    git_exec(
      &parent_work,
      &["submodule", "add", "-b", "master", sub_bare.to_str().unwrap(), "sub"],
    );
    git_exec(&parent_work, &["commit", "-m", "Add sub"]);
    git_exec(&parent_work, &["push", "origin", "master"]);

    fs::write(sub_work.join("v2.md"), "v2\n").unwrap();
    git_exec(&sub_work, &["add", "v2.md"]);
    git_exec(&sub_work, &["commit", "-m", "v2"]);
    git_exec(&sub_work, &["push", "origin", "master"]);
    git_exec(&parent_work.join("sub"), &["pull", "--ff-only", "origin", "master"]);
    git_exec(&parent_work, &["add", "sub"]);
    git_exec(&parent_work, &["commit", "-m", "Bump sub to v2"]);
    git_exec(&parent_work, &["push", "origin", "master"]);

    git_exec(&parent_work.join("sub"), &["reset", "--hard", "HEAD~1"]);
    let res = commit_and_push_repo(
      &parent_work,
      &CommitPushOptions {
        fetch: false,
        ..Default::default()
      },
    );
    assert_eq!(res.status, SyncStatus::Clean);
    assert!(res
      .warnings
      .iter()
      .any(|w| w.contains("Skipping submodule gitlink 'sub'")));
  }

  #[test]
  fn test_transform_workflow_text_upgrades_active_lines_only() {
    let src = concat!(
      "steps:\n",
      "  # uses: actions/checkout@master\n",
      "  - uses: actions/checkout@master\n",
      "  - uses: actions/setup-python@v5\n",
      "  - uses: peaceiris/actions-hugo@v2\n",
      "    with:\n",
      "      hugo-version: \"0.143.1\"\n",
      "  - uses: peaceiris/actions-gh-pages@v3\n",
      "  - uses: actions/setup-java@v2\n",
    );
    let (out, changes) = transform_workflow_text(src, DEFAULT_ACTION_UPGRADES, Some("0.170.1"), &[]);
    assert!(out.contains("# uses: actions/checkout@master"));
    assert!(out.contains("- uses: actions/checkout@v7"));
    assert!(out.contains("- uses: actions/setup-python@v7"));
    assert!(out.contains("- uses: peaceiris/actions-hugo@v3"));
    assert!(out.contains("hugo-version: \"0.170.1\""));
    assert!(out.contains("- uses: peaceiris/actions-gh-pages@v4"));
    assert!(out.contains("- uses: actions/setup-java@v2"));
    assert_eq!(changes.len(), 5);
  }

  #[test]
  fn test_audit_and_upgrade_workflows_commits_only_workflow_files() {
    let tmp = TempDir::new("wf");
    let (work, _) = init_repo_with_remote(&tmp.path, "wf_repo", "master");
    let wf_dir = work.join(".github").join("workflows");
    fs::create_dir_all(&wf_dir).unwrap();
    let wf_file = wf_dir.join("build.yml");
    fs::write(
      &wf_file,
      "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-python@v5\n",
    )
    .unwrap();
    git_exec(&work, &["add", ".github/workflows/build.yml"]);
    git_exec(&work, &["commit", "-m", "Add workflow"]);
    git_exec(&work, &["push", "origin", "master"]);

    fs::write(work.join("README.md"), "# modified locally\n").unwrap();
    fs::write(work.join("staged_note.txt"), "user staged work\n").unwrap();
    git_exec(&work, &["add", "staged_note.txt"]);

    let rep = audit_workflows(&[work.clone()], DEFAULT_ACTION_UPGRADES, None, &[]);
    assert_eq!(rep.repo_count, 1);
    assert_eq!(rep.workflow_file_count, 1);
    assert_eq!(rep.outdated_files.len(), 1);

    let dry = upgrade_workflows(
      &[work.clone()],
      DEFAULT_ACTION_UPGRADES,
      None,
      &[],
      false,
      false,
      true,
      false,
      None,
      1,
    );
    assert_eq!(
      dry.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![WorkflowUpgradeStatus::DryRun]
    );
    assert!(fs::read_to_string(&wf_file).unwrap().contains("actions/checkout@v4"));

    let pushed = upgrade_workflows(
      &[work.clone()],
      DEFAULT_ACTION_UPGRADES,
      None,
      &[],
      true,
      true,
      true,
      false,
      None,
      1,
    );
    assert_eq!(
      pushed.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![WorkflowUpgradeStatus::Pushed]
    );
    let wf_after = fs::read_to_string(&wf_file).unwrap();
    assert!(wf_after.contains("actions/checkout@v7"));
    assert!(wf_after.contains("actions/setup-python@v7"));
    let committed = git_exec(&work, &["show", "--name-only", "--pretty=format:", "HEAD"]);
    assert_eq!(committed, ".github/workflows/build.yml");

    let st = git_exec(&work, &["status", "--porcelain"]);
    assert!(st.contains("A  staged_note.txt"));
    assert!(st.contains("M README.md"));
  }

  #[test]
  fn test_update_theme_submodules_dry_run_push_and_clean() {
    let tmp = TempDir::new("theme_rollout");
    let (theme_work, theme_bare) = init_repo_with_remote(&tmp.path, "theme", "master");
    let (_content_work, content_bare) = init_repo_with_remote(&tmp.path, "content", "content");
    let (site1, site1_bare) = init_repo_with_remote(&tmp.path, "site1", "master");
    let (site2, site2_bare) = init_repo_with_remote(&tmp.path, "site2", "master");
    let (no_theme_site, _) = init_repo_with_remote(&tmp.path, "no_theme", "master");

    for s in [&site1, &site2] {
      git_exec(
        s,
        &[
          "submodule",
          "add",
          "-b",
          "master",
          theme_bare.to_str().unwrap(),
          DEFAULT_THEME_SUBMODULE_PATH,
        ],
      );
      git_exec(
        s,
        &[
          "submodule",
          "add",
          "-b",
          "content",
          content_bare.to_str().unwrap(),
          "content",
        ],
      );
      git_exec(s, &["commit", "-m", "Add submodules"]);
      git_exec(s, &["push", "origin", "master"]);
    }

    // Advance theme remote; dirty content submodule & unstaged README in site1
    fs::write(theme_work.join("bundle.js"), "v2\n").unwrap();
    git_exec(&theme_work, &["add", "bundle.js"]);
    git_exec(&theme_work, &["commit", "-m", "Theme v2"]);
    git_exec(&theme_work, &["push", "origin", "master"]);
    let target_sha = git_exec(&theme_work, &["rev-parse", "HEAD"]);

    fs::write(site1.join("content").join("dirty.md"), "user edit\n").unwrap();
    fs::write(site1.join("README.md"), "# unstaged user edit\n").unwrap();

    // Detach site2's theme submodule HEAD to verify detached recovery
    let old_theme_sha = git_exec(&site2.join(DEFAULT_THEME_SUBMODULE_PATH), &["rev-parse", "HEAD"]);
    git_exec(&site2.join(DEFAULT_THEME_SUBMODULE_PATH), &["checkout", "--detach", &old_theme_sha]);

    let sites = vec![site1.clone(), site2.clone(), no_theme_site.clone()];
    let dry_opts = ThemeUpdateOptions {
      canonical_theme_dir: Some(theme_work.clone()),
      hugo_check: HugoCheckMode::None,
      max_workers: 2,
      ..Default::default()
    };
    let dry_res = update_theme_submodules(&tmp.path, &sites, &dry_opts);
    assert_eq!(
      dry_res.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![
        ThemeUpdateStatus::DryRun,
        ThemeUpdateStatus::DryRun,
        ThemeUpdateStatus::Skipped
      ]
    );
    assert_eq!(
      git_exec(&site1.join(DEFAULT_THEME_SUBMODULE_PATH), &["rev-parse", "HEAD"]),
      old_theme_sha
    );

    let push_opts = ThemeUpdateOptions {
      canonical_theme_dir: Some(theme_work.clone()),
      apply: true,
      push: true,
      hugo_check: HugoCheckMode::None,
      max_workers: 2,
      ..Default::default()
    };
    let push_res = update_theme_submodules(&tmp.path, &sites, &push_opts);
    assert_eq!(
      push_res.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![
        ThemeUpdateStatus::Pushed,
        ThemeUpdateStatus::Pushed,
        ThemeUpdateStatus::Skipped
      ]
    );

    // Verify theme submodule updated, committed --only, pushed, and user dirt untouched
    assert_eq!(
      git_exec(&site1.join(DEFAULT_THEME_SUBMODULE_PATH), &["rev-parse", "HEAD"]),
      target_sha
    );
    assert_eq!(
      git_exec(&site2.join(DEFAULT_THEME_SUBMODULE_PATH), &["rev-parse", "HEAD"]),
      target_sha
    );
    assert_eq!(
      git_exec(&site1, &["show", "--name-only", "--pretty=format:", "HEAD"]),
      DEFAULT_THEME_SUBMODULE_PATH
    );
    assert_eq!(
      git_exec(&site1, &["rev-parse", "HEAD"]),
      git_exec(&site1_bare, &["rev-parse", "master"])
    );
    assert_eq!(
      git_exec(&site2, &["rev-parse", "HEAD"]),
      git_exec(&site2_bare, &["rev-parse", "master"])
    );
    assert!(site1.join("content").join("dirty.md").exists());
    assert!(git_exec(&site1, &["status", "--porcelain"]).contains("M README.md"));

    // Second run is Clean
    let clean_res = update_theme_submodules(&tmp.path, &sites, &push_opts);
    assert_eq!(
      clean_res.iter().map(|r| r.status.clone()).collect::<Vec<_>>(),
      vec![
        ThemeUpdateStatus::Clean,
        ThemeUpdateStatus::Clean,
        ThemeUpdateStatus::Skipped
      ]
    );
  }

  #[test]
  fn test_update_theme_submodules_safety_and_ff_parent() {
    let tmp = TempDir::new("theme_safety");
    let (theme_work, theme_bare) = init_repo_with_remote(&tmp.path, "theme", "master");
    let (site, site_bare) = init_repo_with_remote(&tmp.path, "site", "master");
    git_exec(
      &site,
      &[
        "submodule",
        "add",
        "-b",
        "master",
        theme_bare.to_str().unwrap(),
        DEFAULT_THEME_SUBMODULE_PATH,
      ],
    );
    git_exec(&site, &["commit", "-m", "Add theme"]);
    git_exec(&site, &["push", "origin", "master"]);

    // Advance site remote via clone so local site is behind
    let clone2 = tmp.path.join("site_clone2");
    git_exec(
      &tmp.path,
      &["clone", "-b", "master", site_bare.to_str().unwrap(), clone2.to_str().unwrap()],
    );
    fs::write(clone2.join("remote_note.md"), "remote\n").unwrap();
    git_exec(&clone2, &["add", "remote_note.md"]);
    git_exec(&clone2, &["commit", "-m", "Remote commit"]);
    git_exec(&clone2, &["push", "origin", "master"]);

    // Advance theme
    fs::write(theme_work.join("v2.js"), "v2\n").unwrap();
    git_exec(&theme_work, &["add", "v2.js"]);
    git_exec(&theme_work, &["commit", "-m", "v2"]);
    git_exec(&theme_work, &["push", "origin", "master"]);

    // Staged parent change must refuse
    fs::write(site.join("staged.txt"), "staged\n").unwrap();
    git_exec(&site, &["add", "staged.txt"]);
    let opts = ThemeUpdateOptions {
      canonical_theme_dir: Some(theme_work.clone()),
      apply: true,
      push: true,
      hugo_check: HugoCheckMode::None,
      max_workers: 1,
      ..Default::default()
    };
    let res_staged = update_theme_submodules(&tmp.path, &[site.clone()], &opts);
    assert_eq!(res_staged[0].status, ThemeUpdateStatus::Error);
    assert!(res_staged[0].error.as_deref().unwrap_or("").contains("staged changes"));
    git_exec(&site, &["reset", "HEAD", "staged.txt"]);
    fs::remove_file(site.join("staged.txt")).unwrap();

    // Dirty theme submodule must refuse
    fs::write(site.join(DEFAULT_THEME_SUBMODULE_PATH).join("dirty.js"), "dirty\n").unwrap();
    let res_dirty = update_theme_submodules(&tmp.path, &[site.clone()], &opts);
    assert_eq!(res_dirty[0].status, ThemeUpdateStatus::Error);
    assert!(res_dirty[0].error.as_deref().unwrap_or("").contains("dirty"));
    fs::remove_file(site.join(DEFAULT_THEME_SUBMODULE_PATH).join("dirty.js")).unwrap();

    // Now clean: fast-forwards behind parent, updates theme, commits, and pushes
    let res_ok = update_theme_submodules(&tmp.path, &[site.clone()], &opts);
    assert_eq!(res_ok[0].status, ThemeUpdateStatus::Pushed);
    assert!(res_ok[0].fast_forwarded_parent);
    assert!(site.join("remote_note.md").exists());
  }
}
