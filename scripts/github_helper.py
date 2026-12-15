#!/usr/bin/env python3
"""Helpers for managing and pushing website and curation Git/GitHub repositories."""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import itertools
import logging
import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable

GIT_BASE = "/home/vvasuki/gitland"
MAX_FILE_SIZE_BYTES = 99 * 1024 * 1024

DEFAULT_EXCLUDE_NAMES = frozenset({
  "__pycache__",
  ".pytest_cache",
  ".mypy_cache",
  ".ruff_cache",
  ".DS_Store",
  "Thumbs.db",
})
DEFAULT_EXCLUDE_SUFFIXES = frozenset({".pyc", ".pyo"})

# Local directory names under GIT_BASE when different from GitHub org name.
LOCAL_GROUP_DIRS = {
  "subhAshita": "subhashita",
}
# GitHub org names when different from local directory name under GIT_BASE.
GITHUB_ORGS = {
  "vvasuki-git": "vvasuki",
}

website_repos = {
  "become-hindu": ["become-hindu.github.io"],
  "hindutva": ["hindutva.github.io", "mantra-manuals"],
  "indic-dict": ["indic-dict.github.io"],
  "jyotisham": ["jyotisham.github.io"],
  "sanskrit": ["sanskrit.github.io"],
  "sanskrit-coders": ["llm-eval", "sanskrit-coders.github.io"],
  "subhAshita": ["subhAShita.github.io"],
  "vishvAsa": [
    "AgamaH",
    "AgamaH_brAhmaH",
    "AgamaH_shaivaH",
    "AgamaH_vaiShNavaH",
    "agnirahas.bitbucket.org",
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
  "vvasuki-git": ["vvasuki.github.io"],
  "xetram": ["xetram.github.io"],
}

reg_repos = {
  "sanskrit-coders": [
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
  ],
  "sanskrit": [
    "ashtadhyayi_com_transforms",
    "raw_etexts",
    "raw_etexts_english",
    "raw_etexts_private",
    "sanskrit-documents-dump",
    "telugu-texts",
    "whatisindia_inscriptions_dump",
  ],
  "jyotisham": ["jyotisha"],
  "subhAshita": [
    "app_pratimAlA",
    "app_pratimAlA_scala",
    "sanskrit-couchdb",
    "subhaashita_py",
  ],
  "indic-dict": [
    "stardict-sanskrit", "stardict-tibetan", "stardict-test", "stardict-index",
    "stardict-english", "stardict-sanskrit-vyAkaraNa", "stardict-sanskrit-kAvya",
    "stardict-hindi", "stardict-dictionary-updater", "stardict-sanskrit-student",
    "stardict-telugu", "stardict-malayalam", "stardict-pali", "stardict-ayurveda",
    "stardict-marathi", "stardict-tamil", "stardict-gujarati", "stardict-oriya",
    "stardict-bengali", "stardict-assamese", "stardict-panjabi", "stardict-sinhala",
    "stardict-prakrit", "stardict-kashmiri", "stardict-kannada", "stardict-divehi",
    "stardict-nepali", "stardict-urdu", "stardict-indic-update-aur", "StarDict-1",
    "SanskritDictionariesInstaller", "stardict", "jstardict", "sanDict", "pystardict",
    "dict-tools", "dict-curation", "dsal-scraper", "osx-sanskrit",
  ],
  "indic-transliteration": [
    "detect.js",
    "indic_transliteration_py",
    "indic_transliteration_scala",
    "keyman-keyboards",
    "m17n-db-indic",
    "sanscript.js",
    "sanskrit-fonts",
  ],
  "vvasuki-git": [
    "buildings", "furniture", "health", "html-to-markdown", "jananANu",
    "misc-c", "misc-perl", "misc-python", "misc-scala", "rahah",
    "rahah-rare", "step-install-packages", "sysconf", "vlc-addons",
  ],
  "hindu-comm": [
    "bvparishat", "mags", "mail_stream_advaita-l",
    "mail_stream_indology", "samskrita", "weblogs",
  ],
  "ambuda-org": ["vidyullekha", "vidyut"],
}


def _configure_logging() -> None:
  if not logging.root.handlers:
    logging.basicConfig(
      level=logging.INFO,
      format="%(levelname)s:%(asctime)s:%(module)s:%(lineno)d %(message)s",
    )


def _git_env() -> dict[str, str]:
  env = os.environ.copy()
  env["GIT_TERMINAL_PROMPT"] = "0"
  return env


def _run_git(
  repo_path: str | os.PathLike,
  args: list[str],
  check: bool = False,
) -> subprocess.CompletedProcess:
  cmd = ["git", "-C", os.fspath(repo_path), *args]
  result = subprocess.run(
    cmd,
    capture_output=True,
    text=True,
    check=False,
    env=_git_env(),
  )
  if result.returncode != 0 and check:
    raise subprocess.CalledProcessError(
      result.returncode, cmd, output=result.stdout, stderr=result.stderr
    )
  return result


def _run_git_with_pathspec(
  repo_path: str | os.PathLike,
  args: list[str],
  paths: list[str],
) -> subprocess.CompletedProcess:
  cmd = ["git", "-C", os.fspath(repo_path), *args, "--pathspec-from-file=-", "--pathspec-file-nul"]
  payload = ("\0".join(paths) + "\0").encode("utf-8", errors="surrogateescape")
  return subprocess.run(
    cmd,
    input=payload,
    capture_output=True,
    check=False,
    env=_git_env(),
  )


def run_command(command, check=False, cwd=None, shell=True):
  """Run a command and return stripped stdout."""
  result = subprocess.run(
    command,
    shell=shell,
    capture_output=True,
    text=True,
    check=check,
    cwd=cwd,
    env=_git_env(),
  )
  logging.debug("%s\nfrom %s", result.returncode, command)
  if result.returncode != 0:
    logging.error("Command failed (%s): %s\n%s", result.returncode, command, result.stderr.strip())
  return result.stdout.strip()


def _is_git_repo_root(path: str | os.PathLike) -> bool:
  return os.path.isdir(path) and os.path.exists(os.path.join(path, ".git"))


def _is_ignored_junk(rel_path: str) -> bool:
  parts = Path(rel_path.rstrip("/")).parts
  if any(part in DEFAULT_EXCLUDE_NAMES for part in parts):
    return True
  suffix = Path(rel_path.rstrip("/")).suffix
  return suffix in DEFAULT_EXCLUDE_SUFFIXES


def _parse_porcelain_z(raw: bytes) -> list[tuple[str, str, str | None]]:
  """Parse ``git status --porcelain=v1 -z`` bytes into ``(xy, path, orig_path)``."""
  if not raw:
    return []
  tokens = raw.decode("utf-8", errors="surrogateescape").split("\0")
  entries: list[tuple[str, str, str | None]] = []
  idx = 0
  while idx < len(tokens):
    token = tokens[idx]
    if not token:
      idx += 1
      continue
    if len(token) < 4:
      idx += 1
      continue
    xy = token[:2]
    path = token[3:]
    orig_path = None
    if xy[0] in ("R", "C") or xy[1] in ("R", "C"):
      if idx + 1 < len(tokens):
        orig_path = tokens[idx + 1]
        idx += 2
      else:
        idx += 1
    else:
      idx += 1
    entries.append((xy, path, orig_path))
  return entries


def _get_git_status_entries(
  repo_path: str | os.PathLike,
  ignore_submodules_dirty: bool = True,
) -> list[tuple[str, str, str | None]]:
  args = ["status", "--porcelain=v1", "-z", "-uall"]
  if ignore_submodules_dirty:
    args.append("--ignore-submodules=dirty")
  proc = subprocess.run(
    ["git", "-C", os.fspath(repo_path), *args],
    capture_output=True,
    check=True,
    env=_git_env(),
  )
  return _parse_porcelain_z(proc.stdout)


def _get_submodule_paths(repo_path: str | os.PathLike) -> set[str]:
  res = _run_git(repo_path, ["ls-files", "--stage"])
  submodules: set[str] = set()
  if res.returncode != 0:
    return submodules
  for line in res.stdout.splitlines():
    # Format: "<mode> <sha> <stage>\t<path>"
    if not line.startswith("160000 "):
      continue
    _, _, path = line.partition("\t")
    if path:
      submodules.add(path)
  return submodules


def _get_branch_and_remote(repo_path: str | os.PathLike) -> tuple[str | None, str | None, str | None]:
  """Return ``(branch, remote, upstream_ref)``; ``branch`` is None if detached."""
  br = _run_git(repo_path, ["symbolic-ref", "--short", "-q", "HEAD"])
  if br.returncode != 0:
    return None, None, None
  branch = br.stdout.strip()
  if not branch or branch == "HEAD":
    return None, None, None

  up = _run_git(repo_path, ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
  upstream = up.stdout.strip() if up.returncode == 0 and up.stdout.strip() else None

  rem = _run_git(repo_path, ["config", f"branch.{branch}.remote"])
  remote = rem.stdout.strip() if rem.returncode == 0 and rem.stdout.strip() else None
  if not remote and upstream and "/" in upstream:
    remote = upstream.split("/", 1)[0]
  if not remote:
    remotes = _run_git(repo_path, ["remote"]).stdout.splitlines()
    remote = "origin" if "origin" in remotes else (remotes[0] if remotes else None)

  return branch, remote, upstream


def _get_ahead_behind(repo_path: str | os.PathLike, target_ref: str) -> tuple[int, int] | None:
  res = _run_git(repo_path, ["rev-list", "--left-right", "--count", f"HEAD...{target_ref}"])
  if res.returncode != 0 or not res.stdout.strip():
    return None
  parts = res.stdout.strip().split()
  if len(parts) != 2:
    return None
  return int(parts[0]), int(parts[1])


def _get_remote_default_ref(repo_path: str | os.PathLike, remote: str, branch: str) -> str | None:
  ref = f"{remote}/{branch}"
  res = _run_git(repo_path, ["rev-parse", "--verify", "--quiet", ref])
  if res.returncode == 0:
    return ref
  return None


@dataclass
class RepoSyncResult:
  repo_path: str
  branch: str | None = None
  status: str = "clean"  # clean | updated | dry_run | skipped | conflict | error
  committed_files: list[str] = field(default_factory=list)
  pushed: bool = False
  rebased: bool = False
  fast_forwarded: bool = False
  ahead_before: int = 0
  behind_before: int = 0
  ahead_after: int = 0
  behind_after: int = 0
  warnings: list[str] = field(default_factory=list)
  error: str | None = None


def get_local_repo_path(group: str, repo: str, git_base: str = GIT_BASE) -> str:
  local_group = LOCAL_GROUP_DIRS.get(group, group)
  full_path = os.path.join(git_base, local_group, repo)
  if group == "indic-dict" and repo.startswith("stardict-") and repo != "stardict-dictionary-updater":
    dicts_clone = os.path.join(git_base, "indic-dict", "dicts", repo)
    if os.path.exists(dicts_clone):
      return dicts_clone
    nested = os.path.join(git_base, "indic-dict", "stardict", repo)
    if os.path.exists(nested) or not os.path.exists(full_path):
      return nested
  return full_path


def _collect_repo_paths_from_dict(
  repo_dict: dict[str, list[str]],
  git_base: str = GIT_BASE,
  groups: Iterable[str] | None = None,
  repos: Iterable[str] | None = None,
  scan_groups: Iterable[str] = (),
) -> list[str]:
  """Resolve existing local repository paths from a group->repos dictionary."""
  group_filter = {LOCAL_GROUP_DIRS.get(g, g) for g in groups} if groups else None
  raw_repo_filters = list(repos) if repos else None

  candidates: list[tuple[str, str, str]] = []
  seen_paths: set[str] = set()

  def _add_candidate(group: str, repo: str, path: str) -> None:
    real = os.path.realpath(path)
    if real in seen_paths or not _is_git_repo_root(path):
      return
    seen_paths.add(real)
    candidates.append((group, repo, path))

  if raw_repo_filters:
    for item in raw_repo_filters:
      if os.path.sep in item and _is_git_repo_root(item):
        parent = os.path.basename(os.path.dirname(os.path.abspath(item)))
        _add_candidate(parent, os.path.basename(os.path.abspath(item)), os.path.abspath(item))

  for group, repo_list in repo_dict.items():
    local_group = LOCAL_GROUP_DIRS.get(group, group)
    if group_filter and local_group not in group_filter and group not in group_filter:
      continue
    for repo in repo_list:
      path = get_local_repo_path(group, repo, git_base=git_base)
      _add_candidate(local_group, repo, path)

  for scan_group in scan_groups:
    scan_dir = os.path.join(git_base, scan_group)
    if os.path.isdir(scan_dir) and (not group_filter or scan_group in group_filter):
      for entry in sorted(os.listdir(scan_dir)):
        path = os.path.join(scan_dir, entry)
        _add_candidate(scan_group, entry, path)

  if raw_repo_filters:
    filter_set = set(raw_repo_filters)
    abs_filter_set = {os.path.abspath(x) for x in filter_set}
    filtered: list[str] = []
    for group, repo, path in candidates:
      rel = f"{group}/{repo}"
      if repo in filter_set or rel in filter_set or os.path.abspath(path) in abs_filter_set:
        filtered.append(path)
    return filtered

  return [path for _, _, path in candidates]


def get_website_repo_paths(
  git_base: str = GIT_BASE,
  groups: Iterable[str] | None = None,
  repos: Iterable[str] | None = None,
  include_vishvasa_scan: bool = True,
) -> list[str]:
  """Resolve existing local website repository paths in deterministic order."""
  return _collect_repo_paths_from_dict(
    website_repos,
    git_base=git_base,
    groups=groups,
    repos=repos,
    scan_groups=("vishvAsa",) if include_vishvasa_scan else (),
  )


def get_all_repo_paths(
  git_base: str = GIT_BASE,
  groups: Iterable[str] | None = None,
  repos: Iterable[str] | None = None,
  include_vishvasa_scan: bool = True,
  include_vvasuki_git_scan: bool = True,
) -> list[str]:
  """Resolve all website and regular curation/code repository paths (including doc_curation and vvasuki-git)."""
  combined: dict[str, list[str]] = {}
  for src in (website_repos, reg_repos):
    for group, repo_list in src.items():
      combined.setdefault(group, [])
      for r in repo_list:
        if r not in combined[group]:
          combined[group].append(r)
  scan_groups: list[str] = []
  if include_vishvasa_scan:
    scan_groups.append("vishvAsa")
  if include_vvasuki_git_scan:
    scan_groups.append("vvasuki-git")
  return _collect_repo_paths_from_dict(
    combined,
    git_base=git_base,
    groups=groups,
    repos=repos,
    scan_groups=scan_groups,
  )


def _default_commit_message(repo_path: str, role: str | None = None) -> str:
  if role == "static":
    return "Update static files"
  if role == "content":
    return "Update content"
  return f"Update {os.path.basename(os.path.abspath(repo_path))}"


def commit_and_push_repo(
  repo_path: str,
  commit_message: str | None = None,
  role: str | None = None,
  dry_run: bool = False,
  fetch: bool = True,
  rebase_if_behind: bool = True,
  one_by_one: bool = False,
  skip_untracked: bool = False,
  blocked_submodules: set[str] | None = None,
) -> RepoSyncResult:
  """Stage safe changes, commit, sync with remote, and push a single git repository."""
  res = RepoSyncResult(repo_path=os.path.abspath(repo_path))
  if not _is_git_repo_root(repo_path):
    res.status = "error"
    res.error = "Not a git repository root"
    return res

  branch, remote, upstream = _get_branch_and_remote(repo_path)
  res.branch = branch
  if not branch:
    res.status = "error"
    res.error = "Detached HEAD (refusing to commit/push)"
    return res

  if not remote:
    res.status = "error"
    res.error = f"No git remote configured for branch '{branch}'"
    return res

  entries = _get_git_status_entries(repo_path, ignore_submodules_dirty=True)
  has_head = _run_git(repo_path, ["rev-parse", "--verify", "--quiet", "HEAD"]).returncode == 0
  if not has_head and not entries:
    res.status = "clean"
    res.warnings.append("Empty unborn repository (no commits)")
    return res

  submodule_paths = _get_submodule_paths(repo_path)
  blocked_submodules = set(blocked_submodules or set())

  to_commit: list[str] = []
  to_add_files: list[str] = []
  to_add_deleted: list[str] = []
  to_remove_ad: list[str] = []
  has_unmerged = False
  has_ad_entries = False

  for xy, path, orig_path in entries:
    if "U" in xy or xy in ("AA", "DD"):
      has_unmerged = True
      res.error = f"Unmerged conflict entry: {xy} {path}"
      continue
    if xy == "AD":
      has_ad_entries = True
      res.warnings.append(f"Stale AD index entry detected: {path}")
      to_remove_ad.append(path)
      continue

    if path in submodule_paths:
      if path in blocked_submodules:
        res.warnings.append(f"Skipping submodule gitlink '{path}' (submodule not clean/pushed)")
        continue
      sub_full = os.path.join(repo_path, path)
      if not _is_git_repo_root(sub_full):
        blocked_submodules.add(path)
        res.warnings.append(f"Skipping uninitialized submodule gitlink '{path}'")
        continue
      if not dry_run:
        synced, reason = _is_submodule_synced_with_remote(sub_full, parent_repo=repo_path, sub_rel_path=path)
        if not synced:
          blocked_submodules.add(path)
          res.warnings.append(f"Skipping submodule gitlink '{path}' ({reason})")
          continue
      to_add_files.append(path)
      to_commit.append(path)
      continue

    if xy == "??":
      if skip_untracked:
        res.warnings.append(f"Skipping untracked path (--skip-untracked): {path}")
        continue
      if _is_ignored_junk(path):
        res.warnings.append(f"Skipping ignored cache/junk path: {path}")
        continue

    full_item = os.path.join(repo_path, path)
    if os.path.isfile(full_item) and not os.path.islink(full_item):
      if os.path.getsize(full_item) > MAX_FILE_SIZE_BYTES:
        res.warnings.append(f"Skipping oversized file (>99 MB): {path}")
        continue

    if xy == "??":
      to_add_files.append(path)
    elif xy[1] == "D":
      to_add_deleted.append(path)
    elif xy[1] != " ":
      to_add_files.append(path)
    # Note: entries with xy[1] == " " (like "D ", "M ", "A ", "R ") are already staged.

    to_commit.append(path)
    if orig_path:
      to_commit.append(orig_path)

  if has_unmerged:
    res.status = "conflict"
    return res

  if fetch:
    fetch_res = _run_git(repo_path, ["fetch", remote])
    if fetch_res.returncode != 0:
      res.status = "error"
      res.error = f"git fetch {remote} failed: {fetch_res.stderr.strip()}"
      return res

  target_ref = upstream or _get_remote_default_ref(repo_path, remote, branch)
  if target_ref:
    counts = _get_ahead_behind(repo_path, target_ref)
    if counts:
      res.ahead_before, res.behind_before = counts
  else:
    res.warnings.append(f"No upstream branch for '{branch}'; will push with -u {remote} {branch}")

  if dry_run:
    res.committed_files = to_commit
    res.ahead_after = res.ahead_before + (1 if to_commit else 0)
    res.behind_after = res.behind_before
    if to_commit or res.ahead_before > 0 or res.behind_before > 0 or target_ref is None:
      res.status = "dry_run"
    else:
      res.status = "clean"
    return res

  if to_remove_ad:
    rm_res = _run_git_with_pathspec(repo_path, ["rm", "--cached", "--ignore-unmatch"], to_remove_ad)
    if rm_res.returncode != 0:
      res.status = "error"
      res.error = f"git rm --cached failed: {rm_res.stderr.decode('utf-8', errors='replace').strip()}"
      return res

  if to_add_files:
    add_res = _run_git_with_pathspec(repo_path, ["add"], to_add_files)
    if add_res.returncode != 0:
      res.status = "error"
      res.error = f"git add failed: {add_res.stderr.decode('utf-8', errors='replace').strip()}"
      return res

  if to_add_deleted:
    del_res = _run_git_with_pathspec(repo_path, ["add", "-u"], to_add_deleted)
    if del_res.returncode != 0:
      res.status = "error"
      res.error = f"git add -u failed: {del_res.stderr.decode('utf-8', errors='replace').strip()}"
      return res

  if to_commit:
    # Verify something is actually staged before committing.
    diff_staged = _run_git(repo_path, ["diff", "--cached", "--quiet"])
    if diff_staged.returncode == 1:
      msg = commit_message or _default_commit_message(repo_path, role=role)
      commit_res = _run_git_with_pathspec(repo_path, ["commit", "--only", "-m", msg], to_commit)
      if commit_res.returncode != 0:
        stderr_txt = commit_res.stderr.decode("utf-8", errors="replace").strip()
        stdout_txt = commit_res.stdout.decode("utf-8", errors="replace").strip()
        res.status = "error"
        res.error = f"git commit failed: {stderr_txt or stdout_txt}"
        return res
      res.committed_files = to_commit

  # Re-check cleanliness before any fast-forward/rebase (never use --autostash).
  remaining = _get_git_status_entries(repo_path, ignore_submodules_dirty=True)
  dirty_tracked_or_ad = [
    (xy, p) for xy, p, _ in remaining
    if xy != "??" and p not in blocked_submodules
  ]
  if target_ref:
    counts = _get_ahead_behind(repo_path, target_ref)
    if counts:
      ahead, behind = counts
    else:
      ahead, behind = 0, 0

    if behind > 0:
      if dirty_tracked_or_ad or has_ad_entries:
        res.status = "error"
        res.error = (
          f"Branch is behind {target_ref} by {behind} commit(s) and working tree/index has "
          f"uncommitted entries ({len(dirty_tracked_or_ad)}); refusing unsafe rebase"
        )
        return res
      if ahead == 0:
        ff_res = _run_git(repo_path, ["merge", "--ff-only", target_ref])
        if ff_res.returncode != 0:
          res.status = "error"
          res.error = f"git merge --ff-only {target_ref} failed: {ff_res.stderr.strip()}"
          return res
        res.fast_forwarded = True
      elif rebase_if_behind:
        rb_res = _run_git(repo_path, ["rebase", target_ref])
        if rb_res.returncode != 0:
          _run_git(repo_path, ["rebase", "--abort"])
          res.status = "conflict"
          res.error = f"git rebase {target_ref} failed (aborted): {rb_res.stderr.strip() or rb_res.stdout.strip()}"
          return res
        res.rebased = True
      else:
        res.status = "error"
        res.error = f"Branch diverged from {target_ref} (ahead {ahead}, behind {behind}) and --no-rebase was set"
        return res

    counts_after = _get_ahead_behind(repo_path, target_ref)
    ahead = counts_after[0] if counts_after else 0
    behind = counts_after[1] if counts_after else 0
  else:
    ahead, behind = 1, 0

  if ahead > 0 or target_ref is None:
    if one_by_one and target_ref is not None:
      ok = push_commits_one_by_one(
        repo_path=repo_path,
        remote_name=remote,
        branch_name=branch,
        dry_run=False,
        no_confirm=True,
      )
      if not ok:
        res.status = "error"
        res.error = "push_commits_one_by_one failed"
        return res
    else:
      push_args = ["push"]
      if target_ref is None:
        push_args.extend(["-u", remote, branch])
      else:
        push_args.extend([remote, branch])
      push_res = _run_git(repo_path, push_args)
      if push_res.returncode != 0:
        res.status = "error"
        res.error = f"git push failed: {push_res.stderr.strip()}"
        return res
    res.pushed = True

  if target_ref:
    final_counts = _get_ahead_behind(repo_path, target_ref)
    if final_counts:
      res.ahead_after, res.behind_after = final_counts
  elif res.pushed:
    res.ahead_after, res.behind_after = 0, 0

  if res.committed_files or res.pushed or res.rebased or res.fast_forwarded:
    res.status = "updated"
  else:
    res.status = "clean"
  return res


def _is_submodule_synced_with_remote(
  sub_path: str,
  parent_repo: str | None = None,
  sub_rel_path: str | None = None,
) -> tuple[bool, str | None]:
  """Check whether an initialized submodule is clean, synced (ahead=0, behind=0), and non-rewinding."""
  if not _is_git_repo_root(sub_path):
    return True, None
  branch, remote, upstream = _get_branch_and_remote(sub_path)
  if not branch:
    return False, "detached HEAD"
  target_ref = upstream or (remote and _get_remote_default_ref(sub_path, remote, branch))
  if not target_ref:
    return False, "no remote tracking ref"
  counts = _get_ahead_behind(sub_path, target_ref)
  if counts:
    ahead, behind = counts
    if ahead > 0:
      return False, f"ahead by {ahead} commit(s)"
    if behind > 0:
      return False, f"behind {target_ref} by {behind} commit(s)"
  if parent_repo and sub_rel_path:
    parent_link = _run_git(parent_repo, ["rev-parse", f"HEAD:{sub_rel_path}"])
    sub_head = _run_git(sub_path, ["rev-parse", "HEAD"])
    if parent_link.returncode == 0 and sub_head.returncode == 0:
      p_sha = parent_link.stdout.strip()
      s_sha = sub_head.stdout.strip()
      if p_sha != s_sha:
        # Refuse if staging sub_head would rewind parent's submodule pointer backwards.
        is_anc = _run_git(sub_path, ["merge-base", "--is-ancestor", s_sha, p_sha])
        if is_anc.returncode == 0:
          return False, f"would rewind parent gitlink from {p_sha[:8]} to {s_sha[:8]}"
  entries = _get_git_status_entries(sub_path, ignore_submodules_dirty=True)
  real_dirty = [p for xy, p, _ in entries if not (xy == "??" and _is_ignored_junk(p))]
  if real_dirty:
    return False, f"{len(real_dirty)} dirty file(s)"
  return True, None


def commit_and_push_website(
  repo_path: str,
  commit_message: str | None = None,
  dry_run: bool = False,
  fetch: bool = True,
  rebase_if_behind: bool = True,
  one_by_one: bool = False,
  skip_untracked: bool = False,
  include_themes: bool = False,
) -> list[RepoSyncResult]:
  """Commit and push a website repo and its initialized ``static``/``content`` submodules."""
  results: list[RepoSyncResult] = []
  blocked_submodules: set[str] = set()

  for sub_name in ("static", "content"):
    sub_path = os.path.join(repo_path, sub_name)
    if _is_git_repo_root(sub_path):
      sub_res = commit_and_push_repo(
        sub_path,
        commit_message=commit_message,
        role=sub_name,
        dry_run=dry_run,
        fetch=fetch,
        rebase_if_behind=rebase_if_behind,
        one_by_one=one_by_one,
        skip_untracked=skip_untracked,
      )
      results.append(sub_res)
      if sub_res.status in ("error", "conflict"):
        blocked_submodules.add(sub_name)
      elif dry_run:
        # In dry-run, submodule isn't pushed yet; still allow previewing parent gitlink change.
        pass

  theme_rel = os.path.join("themes", "sanskrit-documentation-theme-hugo")
  theme_path = os.path.join(repo_path, theme_rel)
  if _is_git_repo_root(theme_path):
    if include_themes:
      theme_res = commit_and_push_repo(
        theme_path,
        commit_message=commit_message,
        role="theme",
        dry_run=dry_run,
        fetch=fetch,
        rebase_if_behind=rebase_if_behind,
        one_by_one=one_by_one,
        skip_untracked=skip_untracked,
      )
      results.append(theme_res)
      if theme_res.status in ("error", "conflict"):
        blocked_submodules.add(theme_rel)
    else:
      synced, reason = _is_submodule_synced_with_remote(theme_path)
      if not synced:
        blocked_submodules.add(theme_rel)

  parent_res = commit_and_push_repo(
    repo_path,
    commit_message=commit_message,
    role="site",
    dry_run=dry_run,
    fetch=fetch,
    rebase_if_behind=rebase_if_behind,
    one_by_one=one_by_one,
    skip_untracked=skip_untracked,
    blocked_submodules=blocked_submodules,
  )
  results.append(parent_res)
  return results


def _prefetch_repos(paths: Iterable[str], include_themes: bool = False, max_workers: int = 8) -> set[str]:
  """Pre-fetch unique repos and initialized submodules in parallel. Returns succeeded realpaths."""
  targets: list[str] = []
  seen: set[str] = set()
  sub_names = ["static", "content"] + ([os.path.join("themes", "sanskrit-documentation-theme-hugo")] if include_themes else [])
  for repo_path in paths:
    for candidate in [os.path.join(repo_path, s) for s in sub_names] + [repo_path]:
      real = os.path.realpath(candidate)
      if real in seen or not _is_git_repo_root(candidate):
        continue
      seen.add(real)
      targets.append(candidate)

  def _fetch_one(p: str) -> str | None:
    branch, remote, _ = _get_branch_and_remote(p)
    if not branch or not remote:
      return None
    res = _run_git(p, ["fetch", remote])
    return os.path.realpath(p) if res.returncode == 0 else None

  succeeded: set[str] = set()
  with ThreadPoolExecutor(max_workers=max_workers) as pool:
    for ok_path in pool.map(_fetch_one, targets):
      if ok_path:
        succeeded.add(ok_path)
  return succeeded


def _push_repo_list(
  paths: list[str],
  commit_message: str | None = None,
  dry_run: bool = False,
  fetch: bool = True,
  rebase_if_behind: bool = True,
  one_by_one: bool = False,
  skip_untracked: bool = False,
  include_themes: bool = False,
) -> list[RepoSyncResult]:
  prefetched = _prefetch_repos(paths, include_themes=include_themes) if fetch else set()
  all_results: list[RepoSyncResult] = []
  for repo_path in paths:
    # Skip per-repo fetch when prefetch already succeeded for all subpaths of this repo.
    sub_candidates = [
      os.path.join(repo_path, "static"),
      os.path.join(repo_path, "content"),
      repo_path,
    ]
    if include_themes:
      sub_candidates.append(os.path.join(repo_path, "themes", "sanskrit-documentation-theme-hugo"))
    all_prefetched = fetch and all(
      (not _is_git_repo_root(p)) or (os.path.realpath(p) in prefetched)
      for p in sub_candidates
    )
    all_results.extend(
      commit_and_push_website(
        repo_path=repo_path,
        commit_message=commit_message,
        dry_run=dry_run,
        fetch=(fetch and not all_prefetched),
        rebase_if_behind=rebase_if_behind,
        one_by_one=one_by_one,
        skip_untracked=skip_untracked,
        include_themes=include_themes,
      )
    )
  return all_results


def push_all_websites(
  git_base: str = GIT_BASE,
  groups: Iterable[str] | None = None,
  repos: Iterable[str] | None = None,
  commit_message: str | None = None,
  dry_run: bool = False,
  fetch: bool = True,
  rebase_if_behind: bool = True,
  one_by_one: bool = False,
  skip_untracked: bool = False,
  include_themes: bool = False,
) -> list[RepoSyncResult]:
  """Commit and push all matching website repositories and their submodules."""
  paths = get_website_repo_paths(git_base=git_base, groups=groups, repos=repos)
  return _push_repo_list(
    paths=paths,
    commit_message=commit_message,
    dry_run=dry_run,
    fetch=fetch,
    rebase_if_behind=rebase_if_behind,
    one_by_one=one_by_one,
    skip_untracked=skip_untracked,
    include_themes=include_themes,
  )


def push_all_repos(
  git_base: str = GIT_BASE,
  groups: Iterable[str] | None = None,
  repos: Iterable[str] | None = None,
  commit_message: str | None = None,
  dry_run: bool = False,
  fetch: bool = True,
  rebase_if_behind: bool = True,
  one_by_one: bool = False,
  skip_untracked: bool = False,
  include_themes: bool = False,
) -> list[RepoSyncResult]:
  """Commit and push all website and regular curation/code repos (including doc_curation)."""
  paths = get_all_repo_paths(git_base=git_base, groups=groups, repos=repos)
  return _push_repo_list(
    paths=paths,
    commit_message=commit_message,
    dry_run=dry_run,
    fetch=fetch,
    rebase_if_behind=rebase_if_behind,
    one_by_one=one_by_one,
    skip_untracked=skip_untracked,
    include_themes=include_themes,
  )


def format_sync_summary(results: list[RepoSyncResult], git_base: str = GIT_BASE) -> str:
  lines: list[str] = []
  counts: dict[str, int] = {}
  for r in results:
    counts[r.status] = counts.get(r.status, 0) + 1
    if r.status == "clean" and not r.warnings:
      continue
    rel = os.path.relpath(r.repo_path, git_base) if r.repo_path.startswith(git_base) else r.repo_path
    parts = [f"[{r.status}] {rel} ({r.branch or 'DETACHED'})"]
    if r.committed_files:
      verb = "would commit" if r.status == "dry_run" else "committed"
      parts.append(f"{verb} {len(r.committed_files)} path(s)")
    if r.fast_forwarded:
      parts.append("fast-forwarded")
    if r.rebased:
      parts.append("rebased")
    if r.pushed:
      parts.append("pushed")
    elif r.status == "dry_run" and (r.ahead_after > 0 or r.behind_before > 0):
      parts.append(f"ahead={r.ahead_before}->{r.ahead_after}, behind={r.behind_before}")
    if r.error:
      parts.append(f"ERROR: {r.error}")
    lines.append(" - ".join(parts))
    for w in r.warnings:
      lines.append(f"    warn: {w}")
  header = "Summary: " + ", ".join(f"{k}={v}" for k, v in sorted(counts.items()))
  return "\n".join([header, *lines]) if lines else header


def force_site_rebuild(git_base: str = GIT_BASE):
  for repo_path in get_website_repo_paths(git_base=git_base):
    run_command(command=f'git -C "{repo_path}" commit --allow-empty -m "Force rebuild of site"')


def run_command_in_submodule_repos(command, sub_dirs=None, git_base: str = GIT_BASE):
  for group in sorted(os.listdir(git_base)):
    group_path = os.path.join(git_base, group)
    if not os.path.isdir(group_path):
      continue
    for sub_dir in sorted(os.listdir(group_path)):
      if sub_dirs is not None and sub_dir not in sub_dirs:
        continue
      repo_path = os.path.join(group_path, sub_dir)
      if not os.path.exists(os.path.join(repo_path, ".gitmodules")):
        continue
      logging.info("Processing %s", repo_path)
      run_command(command, cwd=repo_path)


def pull_all(sub_dirs=None):
  command = "git pull --recurse-submodules"
  run_command_in_submodule_repos(command=command, sub_dirs=sub_dirs)


def fsck_all(sub_dirs=None):
  command = "git fsck"
  run_command_in_submodule_repos(command=command, sub_dirs=sub_dirs)


def unshallow_all(sub_dirs=None):
  command = "git submodule foreach -q --recursive 'git fetch --unshallow'"
  run_command_in_submodule_repos(command=command, sub_dirs=sub_dirs)


def set_submodule_branches(sub_dirs=None):
  command = (
    "git submodule foreach -q --recursive "
    "'git checkout -b $(git config -f $toplevel/.gitmodules submodule.$name.branch || echo master) "
    "|| git checkout $(git config -f $toplevel/.gitmodules submodule.$name.branch || echo master)'"
  )
  run_command_in_submodule_repos(command=command, sub_dirs=sub_dirs)
  command = (
    "git submodule foreach -q --recursive "
    "'git branch --set-upstream-to=origin/$(git config -f $toplevel/.gitmodules submodule.$name.branch || echo master) "
    "|| git checkout $(git config -f $toplevel/.gitmodules submodule.$name.branch || echo master)'"
  )
  run_command_in_submodule_repos(command=command, sub_dirs=sub_dirs)


def reclone_all_with_submods():
  for group in os.listdir(GIT_BASE):
    group_path = os.path.join(GIT_BASE, group)
    if not os.path.isdir(group_path) or group in ["vishvAsa", "sanskrit-coders"]:
      logging.info("Skipping %s", group_path)
      continue
    sub_dirs = list(os.listdir(group_path))
    if group in ["vishvAsa"]:
      sub_dirs = list(itertools.dropwhile(lambda x: x != "vedAH_Rk", sub_dirs))
    for sub_dir in sub_dirs:
      repo_path = os.path.join(GIT_BASE, group, sub_dir)
      if sub_dir in ["rahaShTippanyaH", "raw_etexts"] or not os.path.exists(os.path.join(repo_path, ".gitmodules")):
        logging.info("Skipping %s", repo_path)
        continue
      logging.info("Processing %s", repo_path)
      origin_url = _run_git(repo_path, ["config", "--get", "remote.origin.url"]).stdout.strip()
      full_path_tmp = os.path.join(GIT_BASE, group, sub_dir + "_tmp")
      shutil.rmtree(full_path_tmp, ignore_errors=True)
      clone_repo(origin_url, full_path_tmp)
      for f in os.listdir(repo_path):
        if str(f).split(".")[-1] in ["ipr", "iml", "iws"]:
          shutil.copy(os.path.join(repo_path, f), full_path_tmp)
      shutil.rmtree(repo_path)
      shutil.move(full_path_tmp, repo_path)


def clone_repo(origin_url, dest_path):
  os.makedirs(os.path.dirname(dest_path), exist_ok=True)
  default_branch_options = ["master", "main"]
  for default_branch in default_branch_options:
    try:
      command = f'git clone --recurse-submodules -b {default_branch} "{origin_url}" "{dest_path}"'
      run_command(command=command, check=True)
      break
    except subprocess.CalledProcessError:
      logging.error("Failed cloning %s with branch %s.", origin_url, default_branch)


def clone_all_with_submods(groups=None, repos=None):
  def _clone_all_in_dict(repo_dict):
    for group, repo_list in repo_dict.items():
      if groups is not None and group not in groups:
        continue
      github_org = GITHUB_ORGS.get(group, group)
      for repo in repo_list:
        if repos is not None and repo not in repos:
          continue
        full_path = get_local_repo_path(group, repo, git_base=GIT_BASE)
        origin_url = f"https://github.com/{github_org}/{repo}.git"
        if os.path.exists(full_path):
          logging.info("Skipping %s", full_path)
          continue
        clone_repo(origin_url=origin_url, dest_path=full_path)

  _clone_all_in_dict(repo_dict=website_repos)
  _clone_all_in_dict(repo_dict=reg_repos)


def get_modified_files(cwd=None):
  """Get the list of modified tracked files."""
  res = _run_git(cwd or os.getcwd(), ["ls-files", "-m"])
  return res.stdout.splitlines()


def add_commit_push(files, cwd=None):
  """Stage, commit, and push a batch of files."""
  if not files:
    return
  repo = cwd or os.getcwd()
  _run_git(repo, ["add", "--", *files], check=True)
  commit_message = f"Batch commit for files {files[0]} to {files[-1]}"
  _run_git(repo, ["commit", "-m", commit_message], check=True)
  _run_git(repo, ["push"], check=True)


def batch_and_push_modified(dir_path):
  batch_size = 100
  os.chdir(dir_path)
  logging.info("Processing %s", dir_path)
  _run_git(dir_path, ["reset"])
  modified_files = get_modified_files(cwd=dir_path)

  filtered_files = [
    file for file in modified_files
    if os.path.exists(os.path.join(dir_path, file))
    and os.path.getsize(os.path.join(dir_path, file)) <= MAX_FILE_SIZE_BYTES
  ]
  logging.info(
    "Got %d modified files; filtered to %d files below 99 MB.",
    len(modified_files),
    len(filtered_files),
  )
  batch = []
  for file in filtered_files:
    batch.append(file)
    if len(batch) == batch_size:
      add_commit_push(batch, cwd=dir_path)
      batch = []
  if batch:
    add_commit_push(batch, cwd=dir_path)


def push_commits_one_by_one(repo_path, remote_name=None, branch_name=None, dry_run=False, no_confirm=False):
  """Find pending commits in a repository or submodule and push them one by one."""
  if not os.path.isdir(repo_path):
    logging.error("Provided path '%s' is not a valid directory.", repo_path)
    return False

  val = _run_git(repo_path, ["rev-parse", "--is-inside-work-tree"])
  if val.returncode != 0 or val.stdout.strip() != "true":
    logging.error("Provided path '%s' is not a Git repository or submodule.", repo_path)
    return False

  logging.info("Operating in repository: %s", os.path.abspath(repo_path))

  if not branch_name:
    br = _run_git(repo_path, ["rev-parse", "--abbrev-ref", "HEAD"])
    branch_name = br.stdout.strip()
    if br.returncode != 0 or not branch_name or branch_name == "HEAD":
      logging.error("Could not determine current branch or repository is in a detached HEAD state.")
      return False

  if not remote_name:
    rem = _run_git(repo_path, ["config", f"branch.{branch_name}.remote"])
    remote_name = rem.stdout.strip()
    if not remote_name:
      logging.warning("Could not determine a remote for branch '%s'. Defaulting to 'origin'.", branch_name)
      remote_name = "origin"

  logging.info("Target: Pushing to branch '%s' on remote '%s'", branch_name, remote_name)
  _run_git(repo_path, ["fetch", remote_name])

  remote_branch_ref = f"{remote_name}/{branch_name}"
  rev_res = _run_git(repo_path, ["rev-list", f"{remote_branch_ref}..{branch_name}"])
  if rev_res.returncode != 0:
    logging.warning("Could not find remote branch '%s'. Assuming all local commits are pending.", remote_branch_ref)
    rev_res = _run_git(repo_path, ["rev-list", "--reverse", branch_name])
    commit_hashes = rev_res.stdout.splitlines() if rev_res.returncode == 0 else []
  else:
    commit_hashes = rev_res.stdout.splitlines()[::-1] if rev_res.stdout else []

  if not commit_hashes:
    logging.info("Branch '%s' is up to date with '%s'. Nothing to push.", branch_name, remote_branch_ref)
    return True

  total_commits = len(commit_hashes)
  logging.info("Found %d pending commit(s).", total_commits)

  for i, commit_hash in enumerate(commit_hashes):
    commit_msg = _run_git(repo_path, ["log", "-1", "--pretty=%s", commit_hash]).stdout.strip()
    logging.info("(%d/%d) Commit: %s - %s", i + 1, total_commits, commit_hash[:12], commit_msg)

    push_args = ["push", remote_name, f"{commit_hash}:{branch_name}"]
    if dry_run:
      logging.info("  [DRY RUN] Would execute: git %s", " ".join(push_args))
      continue

    if not no_confirm:
      response = input("  Push this commit? [Y/n/q] ").lower()
      if response == "q":
        return False
      if response in ("n",) or response not in ("y", ""):
        continue

    push_res = _run_git(repo_path, push_args)
    if push_res.returncode != 0:
      logging.error("Failed to push commit %s: %s", commit_hash[:12], push_res.stderr.strip())
      return False

  logging.info("All pending commits have been pushed successfully.")
  return True


DEFAULT_ACTION_UPGRADES: tuple[tuple[str, str], ...] = (
  (r"actions/checkout@(?:master|v[1-6])", "actions/checkout@v7"),
  (r"actions/setup-python@v[1-6]", "actions/setup-python@v7"),
  (r"actions/setup-node@v[1-6]", "actions/setup-node@v7"),
  (r"actions/setup-java@v[3-5]", "actions/setup-java@v6"),
  (r"actions/github-script@v[1-8]", "actions/github-script@v9"),
  (r"actions/upload-artifact@v[1-6]", "actions/upload-artifact@v7"),
  (r"actions/download-artifact@v[1-7]", "actions/download-artifact@v8"),
  (r"peaceiris/actions-gh-pages@v[1-3]", "peaceiris/actions-gh-pages@v4"),
  (r"peaceiris/actions-hugo@v[1-2]", "peaceiris/actions-hugo@v3"),
  (r"rlespinasse/github-slug-action@v[1-3](?:\.x|\.\d+)*", "rlespinasse/github-slug-action@v4"),
  (r"tj-actions/changed-files@v(?:[1-3]?\d|4[0-6])", "tj-actions/changed-files@v47"),
  (r"gradle/actions/setup-gradle@v[1-5]", "gradle/actions/setup-gradle@v6"),
  (r"webfactory/ssh-agent@v0\.[0-9]\.\d+", "webfactory/ssh-agent@v0.10.0"),
)

_USES_LINE_RE = re.compile(r"^([ \t]*-?[ \t]*uses:[ \t]*)(\S+)(.*)$")
_HUGO_VER_LINE_RE = re.compile(r'^([ \t]*hugo-version:[ \t]*["\']?)([0-9]+\.[0-9]+\.[0-9]+)(["\']?.*)$')


@dataclass
class WorkflowAuditReport:
  repo_count: int = 0
  workflow_file_count: int = 0
  action_counts: dict[str, int] = field(default_factory=dict)
  hugo_version_counts: dict[str, int] = field(default_factory=dict)
  outdated_files: dict[str, list[str]] = field(default_factory=dict)


@dataclass
class WorkflowUpgradeResult:
  repo_path: str
  branch: str | None = None
  status: str = "clean"  # clean | dry_run | updated | pushed | skipped | error
  changed_files: list[str] = field(default_factory=list)
  changes: list[str] = field(default_factory=list)
  commit_sha: str | None = None
  error: str | None = None


def _iter_workflow_files(repo_dir: str) -> list[str]:
  wf_dir = os.path.join(repo_dir, ".github", "workflows")
  if not os.path.isdir(wf_dir):
    return []
  return [
    os.path.join(wf_dir, fn)
    for fn in sorted(os.listdir(wf_dir))
    if fn.endswith((".yml", ".yaml")) and os.path.isfile(os.path.join(wf_dir, fn))
  ]


def _group_workflow_repo_dirs(repo_paths: Iterable[str]) -> list[list[str]]:
  """Group git repo directories with workflows by parent repo in static -> content -> parent order."""
  groups: list[list[str]] = []
  seen: set[str] = set()
  for repo_path in repo_paths:
    site_dirs: list[str] = []
    for sub in ("static", "content", ""):
      d = os.path.join(repo_path, sub) if sub else repo_path
      real = os.path.realpath(d)
      if real in seen or not _is_git_repo_root(d):
        continue
      if _iter_workflow_files(d):
        seen.add(real)
        site_dirs.append(d)
    if site_dirs:
      groups.append(site_dirs)
  return groups


def transform_workflow_text(
  text: str,
  *,
  action_upgrades: Iterable[tuple[str, str]] = DEFAULT_ACTION_UPGRADES,
  hugo_version: str | None = None,
  replacements: Iterable[tuple[str, str]] = (),
) -> tuple[str, list[str]]:
  """Apply action upgrades, optional Hugo version bump, and literal replacements to a workflow YAML."""
  compiled = [(re.compile(f"^{pat}$"), repl) for pat, repl in action_upgrades]
  literal_repls = list(replacements)
  changes: list[str] = []
  out_lines: list[str] = []

  for line in text.splitlines(keepends=True):
    eol = ""
    if line.endswith("\r\n"):
      body, eol = line[:-2], "\r\n"
    elif line.endswith("\n"):
      body, eol = line[:-1], "\n"
    else:
      body = line

    stripped = body.lstrip()
    if not stripped.startswith("#"):
      m_use = _USES_LINE_RE.match(body)
      if m_use:
        prefix, action, suffix = m_use.groups()
        new_action = action
        for pat_re, repl in compiled:
          if pat_re.match(new_action):
            new_action = repl
            break
        if new_action != action:
          changes.append(f"{action} -> {new_action}")
          body = f"{prefix}{new_action}{suffix}"
      elif hugo_version:
        m_hugo = _HUGO_VER_LINE_RE.match(body)
        if m_hugo:
          prefix, old_ver, suffix = m_hugo.groups()
          if old_ver != hugo_version:
            changes.append(f"hugo-version {old_ver} -> {hugo_version}")
            body = f"{prefix}{hugo_version}{suffix}"

      for old_s, new_s in literal_repls:
        if old_s in body:
          body = body.replace(old_s, new_s)
          changes.append(f"{old_s} -> {new_s}")

    out_lines.append(body + eol)

  return "".join(out_lines), changes


def audit_workflows(
  repo_paths: Iterable[str],
  *,
  action_upgrades: Iterable[tuple[str, str]] = DEFAULT_ACTION_UPGRADES,
  hugo_version: str | None = None,
  replacements: Iterable[tuple[str, str]] = (),
) -> WorkflowAuditReport:
  """Audit GitHub Actions workflows across repositories and initialized submodules."""
  report = WorkflowAuditReport()
  for site_dirs in _group_workflow_repo_dirs(repo_paths):
    for repo_dir in site_dirs:
      report.repo_count += 1
      for wf_path in _iter_workflow_files(repo_dir):
        report.workflow_file_count += 1
        txt = Path(wf_path).read_text(encoding="utf-8", errors="replace")
        for line in txt.splitlines():
          if line.lstrip().startswith("#"):
            continue
          m_use = _USES_LINE_RE.match(line)
          if m_use:
            act = m_use.group(2)
            report.action_counts[act] = report.action_counts.get(act, 0) + 1
          m_hugo = _HUGO_VER_LINE_RE.match(line)
          if m_hugo:
            ver = m_hugo.group(2)
            report.hugo_version_counts[ver] = report.hugo_version_counts.get(ver, 0) + 1
        new_txt, changes = transform_workflow_text(
          txt,
          action_upgrades=action_upgrades,
          hugo_version=hugo_version,
          replacements=replacements,
        )
        if new_txt != txt:
          report.outdated_files[wf_path] = changes
  return report


def format_workflow_audit(report: WorkflowAuditReport, git_base: str = GIT_BASE) -> str:
  lines = [
    f"Workflow audit: repos={report.repo_count}, files={report.workflow_file_count}, outdated={len(report.outdated_files)}"
  ]
  if report.action_counts:
    lines.append("Actions:")
    for act, cnt in sorted(report.action_counts.items()):
      lines.append(f"  {cnt:4d}  {act}")
  if report.hugo_version_counts:
    lines.append("Hugo versions:")
    for ver, cnt in sorted(report.hugo_version_counts.items()):
      lines.append(f"  {cnt:4d}  {ver}")
  if report.outdated_files:
    lines.append("Outdated workflow files:")
    for path, changes in sorted(report.outdated_files.items()):
      rel = os.path.relpath(path, git_base) if path.startswith(git_base) else path
      uniq = ", ".join(dict.fromkeys(changes))
      lines.append(f"  {rel}: {uniq}")
  return "\n".join(lines)


def _upgrade_workflow_repo_dir(
  repo_dir: str,
  *,
  action_upgrades: Iterable[tuple[str, str]] = DEFAULT_ACTION_UPGRADES,
  hugo_version: str | None = None,
  replacements: Iterable[tuple[str, str]] = (),
  apply: bool = False,
  push: bool = False,
  fetch: bool = True,
  allow_ahead: bool = False,
  commit_message: str | None = None,
) -> WorkflowUpgradeResult:
  branch, remote, upstream = _get_branch_and_remote(repo_dir)
  res = WorkflowUpgradeResult(repo_path=repo_dir, branch=branch)

  planned: list[tuple[str, str, list[str]]] = []
  for wf_path in _iter_workflow_files(repo_dir):
    txt = Path(wf_path).read_text(encoding="utf-8", errors="replace")
    new_txt, changes = transform_workflow_text(
      txt,
      action_upgrades=action_upgrades,
      hugo_version=hugo_version,
      replacements=replacements,
    )
    if new_txt != txt:
      planned.append((wf_path, new_txt, changes))

  if not planned:
    res.status = "clean"
    return res

  res.changed_files = [os.path.relpath(p, repo_dir) for p, _, _ in planned]
  for _, _, ch in planned:
    res.changes.extend(ch)

  if not apply:
    res.status = "dry_run"
    return res

  if push:
    if not branch or not remote:
      res.status = "error"
      res.error = "Detached HEAD or missing remote"
      return res
    wf_status = _run_git(repo_dir, ["status", "--porcelain", "--", ".github/workflows"]).stdout.strip()
    if wf_status:
      res.status = "error"
      res.error = "Uncommitted changes already exist under .github/workflows"
      return res
    if fetch:
      f_res = _run_git(repo_dir, ["fetch", remote, branch])
      if f_res.returncode != 0:
        res.status = "error"
        res.error = f"git fetch {remote} {branch} failed: {f_res.stderr.strip()}"
        return res
    target_ref = upstream or _get_remote_default_ref(repo_dir, remote, branch)
    if target_ref:
      counts = _get_ahead_behind(repo_dir, target_ref)
      if counts:
        ahead, behind = counts
        if ahead > 0 and not allow_ahead:
          res.status = "error"
          res.error = f"Branch is ahead of {target_ref} by {ahead} commit(s); pass --allow-ahead to push"
          return res
        if behind > 0:
          entries = _get_git_status_entries(repo_dir, ignore_submodules_dirty=True)
          dirty_tracked = [p for xy, p, _ in entries if xy != "??"]
          if dirty_tracked:
            res.status = "error"
            res.error = f"Behind {target_ref} by {behind} commit(s) with dirty tracked files"
            return res
          ff = _run_git(repo_dir, ["merge", "--ff-only", target_ref])
          if ff.returncode != 0:
            res.status = "error"
            res.error = f"git merge --ff-only {target_ref} failed: {ff.stderr.strip()}"
            return res

  for wf_path, new_txt, _ in planned:
    Path(wf_path).write_text(new_txt, encoding="utf-8")

  if not push:
    res.status = "updated"
    return res

  msg = commit_message or (
    f"Upgrade Hugo to {hugo_version} in GitHub Actions workflows"
    if hugo_version and not action_upgrades
    else "Upgrade GitHub Actions workflows"
  )
  c_res = _run_git(repo_dir, ["commit", "--only", "-m", msg, "--", *res.changed_files])
  if c_res.returncode != 0:
    res.status = "error"
    res.error = f"git commit failed: {c_res.stderr.strip() or c_res.stdout.strip()}"
    return res

  p_res = _run_git(repo_dir, ["push", remote, branch])
  if p_res.returncode != 0:
    res.status = "error"
    res.error = f"git push failed: {p_res.stderr.strip()}"
    return res

  res.commit_sha = _run_git(repo_dir, ["rev-parse", "--short", "HEAD"]).stdout.strip()
  res.status = "pushed"
  return res


def upgrade_workflows(
  repo_paths: Iterable[str],
  *,
  action_upgrades: Iterable[tuple[str, str]] = DEFAULT_ACTION_UPGRADES,
  hugo_version: str | None = None,
  replacements: Iterable[tuple[str, str]] = (),
  apply: bool = False,
  push: bool = False,
  fetch: bool = True,
  allow_ahead: bool = False,
  commit_message: str | None = None,
  max_workers: int = 8,
) -> list[WorkflowUpgradeResult]:
  """Upgrade workflow files across repos (static -> content -> parent sequentially per site)."""
  site_groups = _group_workflow_repo_dirs(repo_paths)

  def _process_group(dirs: list[str]) -> list[WorkflowUpgradeResult]:
    return [
      _upgrade_workflow_repo_dir(
        d,
        action_upgrades=action_upgrades,
        hugo_version=hugo_version,
        replacements=replacements,
        apply=apply,
        push=push,
        fetch=fetch,
        allow_ahead=allow_ahead,
        commit_message=commit_message,
      )
      for d in dirs
    ]

  results: list[WorkflowUpgradeResult] = []
  if max_workers <= 1 or len(site_groups) <= 1:
    for grp in site_groups:
      results.extend(_process_group(grp))
  else:
    with ThreadPoolExecutor(max_workers=max_workers) as pool:
      for grp_res in pool.map(_process_group, site_groups):
        results.extend(grp_res)
  return results


def format_workflow_upgrade_summary(results: list[WorkflowUpgradeResult], git_base: str = GIT_BASE) -> str:
  counts: dict[str, int] = {}
  lines: list[str] = []
  for r in results:
    counts[r.status] = counts.get(r.status, 0) + 1
    if r.status == "clean":
      continue
    rel = os.path.relpath(r.repo_path, git_base) if r.repo_path.startswith(git_base) else r.repo_path
    uniq = ", ".join(dict.fromkeys(r.changes))
    extra = f" ({r.commit_sha})" if r.commit_sha else ""
    if r.error:
      lines.append(f"  [{r.status}] {rel} ({r.branch or 'DETACHED'}): ERROR: {r.error}")
    else:
      lines.append(f"  [{r.status}] {rel} ({r.branch or 'DETACHED'}){extra}: {len(r.changed_files)} file(s) [{uniq}]")
  header = "Summary: " + ", ".join(f"{k}={v}" for k, v in sorted(counts.items()))
  return "\n".join([header, *lines]) if lines else header


def update_workflow_files(source_dir, file_path, base_dir="/home/vvasuki/gitland/vishvAsa"):
  src_file = os.path.join(base_dir, source_dir, file_path)
  for entry in os.listdir(base_dir):
    entry_dir = os.path.join(base_dir, entry)
    if os.path.isdir(entry_dir) and entry != source_dir:
      target_file = os.path.join(entry_dir, file_path)
      target_dir = os.path.dirname(target_file)
      content_dir = os.path.join(entry_dir, "content/.github/workflows")
      if os.path.isdir(target_dir) and os.path.isdir(content_dir):
        try:
          shutil.copy2(src_file, target_file)
          print(f"Copied to {target_file}")
        except Exception as e:
          print(f"Failed to copy to {target_file}: {e}")


def run_command_in_subdirs_with_content_mod(command):
  base_dir = "/home/vvasuki/gitland/vishvAsa"
  for entry in os.listdir(base_dir):
    if os.path.isdir(os.path.join(base_dir, entry)):
      target_dir = os.path.join(base_dir, entry, "content/.github/workflows")
      if os.path.isdir(target_dir):
        run_command(command=command % entry, check=True, cwd=base_dir)


def run_command_in_subdirs_without_content_mod(command):
  base_dir = "/home/vvasuki/gitland/vishvAsa"
  for entry in os.listdir(base_dir):
    if os.path.isdir(os.path.join(base_dir, entry)):
      target_dir = os.path.join(base_dir, entry, "content/.github/workflows")
      if not os.path.isdir(target_dir):
        run_command(command=command % entry, check=True, cwd=base_dir)


def _build_arg_parser() -> argparse.ArgumentParser:
  parser = argparse.ArgumentParser(description="Git/GitHub helper for website and curation repos.")
  sub = parser.add_subparsers(dest="command", required=True)

  def _add_repo_filter_args(p: argparse.ArgumentParser) -> None:
    p.add_argument("--git-base", default=GIT_BASE, help=f"Base gitland directory (default: {GIT_BASE})")
    p.add_argument("--group", action="append", dest="groups", help="Filter by group/org (repeatable)")
    p.add_argument("--repo", action="append", dest="repos", help="Filter by repo name, group/repo, or path (repeatable)")

  def _add_push_args(p: argparse.ArgumentParser) -> None:
    _add_repo_filter_args(p)
    p.add_argument("-m", "--message", default=None, help="Commit message (default: contextual)")
    p.add_argument("--dry-run", action="store_true", help="Inspect and print planned actions without modifying repos")
    p.add_argument("--no-fetch", action="store_true", help="Skip git fetch before comparing with upstream")
    p.add_argument("--no-rebase", action="store_true", help="Do not rebase if diverged from upstream")
    p.add_argument("--one-by-one", action="store_true", help="Push pending commits one by one")
    p.add_argument("--skip-untracked", action="store_true", help="Do not stage untracked files")
    p.add_argument("--include-themes", action="store_true", help="Also commit/push themes/ submodule if dirty")

  p_push = sub.add_parser("push-websites", help="Commit and push website repos (including static/content submodules).")
  _add_push_args(p_push)

  p_push_all = sub.add_parser("push-all", help="Commit and push all website and regular repos (including doc_curation).")
  _add_push_args(p_push_all)

  p_status = sub.add_parser("status-websites", help="Dry-run status summary across website repos and submodules.")
  _add_repo_filter_args(p_status)
  p_status.add_argument("--no-fetch", action="store_true")

  p_status_all = sub.add_parser("status-all", help="Dry-run status summary across all website and regular repos.")
  _add_repo_filter_args(p_status_all)
  p_status_all.add_argument("--no-fetch", action="store_true")

  p_one = sub.add_parser("push-one-by-one", help="Push pending commits in a repo one by one.")
  p_one.add_argument("repo_path", help="Path to git repository or submodule")
  p_one.add_argument("--remote", default=None)
  p_one.add_argument("--branch", default=None)
  p_one.add_argument("--dry-run", action="store_true")
  p_one.add_argument("--no-confirm", action="store_true")

  p_pull = sub.add_parser("pull-all", help="Run git pull --recurse-submodules in submodule repos.")
  p_pull.add_argument("--sub-dir", action="append", dest="sub_dirs")

  def _add_workflow_args(p: argparse.ArgumentParser) -> None:
    _add_repo_filter_args(p)
    p.add_argument("--scope", choices=("websites", "all"), default="websites", help="Repo set to scan (default: websites)")
    p.add_argument("--hugo-version", default=None, help="Target Hugo version to enforce in workflows (e.g. 0.170.1)")
    p.add_argument(
      "--replace",
      action="append",
      default=[],
      dest="replacements",
      help="Additional literal replacement OLD=NEW on non-comment lines (repeatable)",
    )
    p.add_argument("--no-default-actions", action="store_true", help="Skip built-in Node 24 action version upgrades")

  p_wf_audit = sub.add_parser("audit-workflows", help="Audit GitHub Actions workflows across website or all repos.")
  _add_workflow_args(p_wf_audit)

  p_wf_up = sub.add_parser("upgrade-workflows", help="Upgrade GitHub Actions versions/Hugo version across repos.")
  _add_workflow_args(p_wf_up)
  p_wf_up.add_argument("--apply", action="store_true", help="Write workflow edits to disk (default: dry-run)")
  p_wf_up.add_argument("--push", action="store_true", help="Commit --only .github/workflows and push (implies --apply)")
  p_wf_up.add_argument("--no-fetch", action="store_true", help="Skip git fetch before pushing")
  p_wf_up.add_argument("--allow-ahead", action="store_true", help="Allow pushing even if branch already has unpushed commits")
  p_wf_up.add_argument("-m", "--message", default=None, help="Commit message for workflow updates")
  p_wf_up.add_argument("--workers", type=int, default=8, help="Max concurrent site workers (default: 8)")

  sub.add_parser("force-rebuild", help="Create empty commits across website repos to trigger CI rebuilds.")
  return parser


def _parse_replacements(raw_items: Iterable[str]) -> list[tuple[str, str]]:
  parsed: list[tuple[str, str]] = []
  for item in raw_items:
    if "=" not in item:
      raise ValueError(f"Invalid --replace value (expected OLD=NEW): {item!r}")
    old, new = item.split("=", 1)
    parsed.append((old, new))
  return parsed


def main(argv: list[str] | None = None) -> int:
  _configure_logging()
  parser = _build_arg_parser()
  args = parser.parse_args(argv)

  if args.command in ("audit-workflows", "upgrade-workflows"):
    path_fn = get_website_repo_paths if args.scope == "websites" else get_all_repo_paths
    paths = path_fn(git_base=args.git_base, groups=args.groups, repos=args.repos)
    action_upgrades = () if args.no_default_actions else DEFAULT_ACTION_UPGRADES
    repls = _parse_replacements(args.replacements)
    if args.command == "audit-workflows":
      report = audit_workflows(
        paths,
        action_upgrades=action_upgrades,
        hugo_version=args.hugo_version,
        replacements=repls,
      )
      print(format_workflow_audit(report, git_base=args.git_base))
      return 0
    results = upgrade_workflows(
      paths,
      action_upgrades=action_upgrades,
      hugo_version=args.hugo_version,
      replacements=repls,
      apply=(args.apply or args.push),
      push=args.push,
      fetch=not args.no_fetch,
      allow_ahead=args.allow_ahead,
      commit_message=args.message,
      max_workers=args.workers,
    )
    print(format_workflow_upgrade_summary(results, git_base=args.git_base))
    return 1 if any(r.status == "error" for r in results) else 0

  if args.command in ("push-websites", "push-all"):
    fn = push_all_websites if args.command == "push-websites" else push_all_repos
    results = fn(
      git_base=args.git_base,
      groups=args.groups,
      repos=args.repos,
      commit_message=args.message,
      dry_run=args.dry_run,
      fetch=not args.no_fetch,
      rebase_if_behind=not args.no_rebase,
      one_by_one=args.one_by_one,
      skip_untracked=args.skip_untracked,
      include_themes=args.include_themes,
    )
    print(format_sync_summary(results, git_base=args.git_base))
    has_errors = any(r.status in ("error", "conflict") for r in results)
    return 1 if has_errors else 0

  if args.command in ("status-websites", "status-all"):
    fn = push_all_websites if args.command == "status-websites" else push_all_repos
    results = fn(
      git_base=args.git_base,
      groups=args.groups,
      repos=args.repos,
      dry_run=True,
      fetch=not args.no_fetch,
    )
    print(format_sync_summary(results, git_base=args.git_base))
    has_errors = any(r.status in ("error", "conflict") for r in results)
    return 1 if has_errors else 0

  if args.command == "push-one-by-one":
    ok = push_commits_one_by_one(
      repo_path=args.repo_path,
      remote_name=args.remote,
      branch_name=args.branch,
      dry_run=args.dry_run,
      no_confirm=args.no_confirm,
    )
    return 0 if ok else 1

  if args.command == "pull-all":
    pull_all(sub_dirs=args.sub_dirs)
    return 0

  if args.command == "force-rebuild":
    force_site_rebuild()
    return 0

  return 1


if __name__ == "__main__":
  raise SystemExit(main())
