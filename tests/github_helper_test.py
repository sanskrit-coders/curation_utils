"""Tests for scripts/github_helper.py using temporary local git repositories."""

from __future__ import annotations

import importlib.util
import os
import subprocess
from pathlib import Path

import pytest

SCRIPT_PATH = Path(__file__).resolve().parent.parent / "scripts" / "github_helper.py"


@pytest.fixture(autouse=True)
def _isolated_git_env(monkeypatch):
  """Isolate git identity and ignore host ~/.gitconfig so tests match clean CI runners."""
  monkeypatch.setenv("GIT_AUTHOR_NAME", "Test User")
  monkeypatch.setenv("GIT_AUTHOR_EMAIL", "test@example.com")
  monkeypatch.setenv("GIT_COMMITTER_NAME", "Test User")
  monkeypatch.setenv("GIT_COMMITTER_EMAIL", "test@example.com")
  monkeypatch.setenv("GIT_CONFIG_GLOBAL", "/dev/null")
  monkeypatch.setenv("GIT_CONFIG_NOSYSTEM", "1")


def _load_helper():
  import sys
  spec = importlib.util.spec_from_file_location("github_helper", SCRIPT_PATH)
  mod = importlib.util.module_from_spec(spec)
  assert spec.loader is not None
  sys.modules[spec.name] = mod
  spec.loader.exec_module(mod)
  return mod


def _git(cwd: Path, *args: str) -> str:
  env = os.environ.copy()
  env["GIT_AUTHOR_NAME"] = "Test User"
  env["GIT_AUTHOR_EMAIL"] = "test@example.com"
  env["GIT_COMMITTER_NAME"] = "Test User"
  env["GIT_COMMITTER_EMAIL"] = "test@example.com"
  env["GIT_TERMINAL_PROMPT"] = "0"
  # Allow local file:// submodule clones in tests without changing global git config.
  proc = subprocess.run(
    ["git", "-c", "protocol.file.allow=always", "-C", str(cwd), *args],
    capture_output=True,
    text=True,
    check=True,
    env=env,
  )
  return proc.stdout.strip()


def _init_repo_with_remote(tmp_path: Path, name: str, branch: str = "master") -> tuple[Path, Path]:
  bare = tmp_path / f"{name}.git"
  bare.mkdir()
  _git(bare, "init", "--bare", "-b", branch)

  work = tmp_path / name
  _git(tmp_path, "clone", str(bare), str(work))
  _git(work, "config", "core.excludesfile", "/dev/null")
  _git(work, "checkout", "-B", branch)
  (work / "README.md").write_text(f"# {name}\n", encoding="utf-8")
  _git(work, "add", "README.md")
  _git(work, "commit", "-m", "Initial commit")
  _git(work, "push", "-u", "origin", branch)
  return work, bare


def test_website_with_submodules_dry_run_and_push(tmp_path: Path):
  gh = _load_helper()

  # Create separate bare remotes for static, content, and parent site
  static_seed, static_bare = _init_repo_with_remote(tmp_path, "site_static", branch="static_files")
  content_seed, content_bare = _init_repo_with_remote(tmp_path, "site_content", branch="content")
  site_work, site_bare = _init_repo_with_remote(tmp_path, "site_master", branch="master")

  _git(site_work, "submodule", "add", "-b", "static_files", str(static_bare), "static")
  _git(site_work, "submodule", "add", "-b", "content", str(content_bare), "content")
  _git(site_work / "static", "config", "core.excludesfile", "/dev/null")
  _git(site_work / "content", "config", "core.excludesfile", "/dev/null")
  _git(site_work, "commit", "-m", "Add submodules")
  _git(site_work, "push", "origin", "master")

  # Make edits in static, content, plus __pycache__ junk in content
  (site_work / "static" / "a.md").write_text("static text\n", encoding="utf-8")
  (site_work / "content" / "b.md").write_text("content text\n", encoding="utf-8")
  cache_dir = site_work / "content" / "pkg" / "__pycache__"
  cache_dir.mkdir(parents=True)
  (cache_dir / "mod.cpython-312.pyc").write_bytes(b"\x00\x01")

  # Dry run must not mutate anything
  dry_results = gh.commit_and_push_website(str(site_work), dry_run=True)
  assert [r.status for r in dry_results] == ["dry_run", "dry_run", "clean"]
  assert any("__pycache__" in w for w in dry_results[1].warnings)
  assert _git(site_work / "static", "rev-parse", "HEAD") == _git(static_seed, "rev-parse", "HEAD")

  # Real run commits & pushes static -> content -> parent master
  results = gh.commit_and_push_website(str(site_work), dry_run=False)
  assert [r.status for r in results] == ["updated", "updated", "updated"]
  assert all(r.pushed for r in results)

  # Verify __pycache__ was NOT committed into content
  tracked_content = _git(site_work / "content", "ls-files")
  assert "b.md" in tracked_content
  assert "__pycache__" not in tracked_content

  # Verify bare remotes received the commits and parent master points to latest submodule SHAs
  assert _git(site_work / "static", "rev-parse", "HEAD") == _git(static_bare, "rev-parse", "static_files")
  assert _git(site_work / "content", "rev-parse", "HEAD") == _git(content_bare, "rev-parse", "content")
  assert _git(site_work, "rev-parse", "HEAD") == _git(site_bare, "rev-parse", "master")
  assert _git(site_work, "status", "--porcelain", "--ignore-submodules=dirty") == ""


def test_commit_and_push_repo_rebases_when_diverged(tmp_path: Path):
  gh = _load_helper()
  work1, bare = _init_repo_with_remote(tmp_path, "repo1", branch="content")

  # Second clone pushes an upstream commit
  work2 = tmp_path / "repo2"
  _git(tmp_path, "clone", "-b", "content", str(bare), str(work2))
  (work2 / "remote_file.md").write_text("from remote\n", encoding="utf-8")
  _git(work2, "add", "remote_file.md")
  _git(work2, "commit", "-m", "Remote commit")
  _git(work2, "push", "origin", "content")

  # Local clone modifies a different file
  (work1 / "site_file.md").write_text("from site\n", encoding="utf-8")
  res = gh.commit_and_push_repo(str(work1), commit_message="Site commit")
  assert res.status == "updated"
  assert res.rebased is True
  assert res.pushed is True
  assert _git(work1, "rev-parse", "HEAD") == _git(bare, "rev-parse", "content")


def test_commit_and_push_repo_aborts_conflicting_rebase(tmp_path: Path):
  gh = _load_helper()
  work1, bare = _init_repo_with_remote(tmp_path, "repo1", branch="content")

  work2 = tmp_path / "repo2"
  _git(tmp_path, "clone", "-b", "content", str(bare), str(work2))
  (work2 / "README.md").write_text("remote change\n", encoding="utf-8")
  _git(work2, "add", "README.md")
  _git(work2, "commit", "-m", "Remote edit")
  _git(work2, "push", "origin", "content")

  (work1 / "README.md").write_text("local conflicting change\n", encoding="utf-8")
  res = gh.commit_and_push_repo(str(work1))
  assert res.status == "conflict"
  assert not (work1 / ".git" / "rebase-merge").exists()


def test_detached_head_refuses_push(tmp_path: Path):
  gh = _load_helper()
  work, _ = _init_repo_with_remote(tmp_path, "detached", branch="master")
  head_sha = _git(work, "rev-parse", "HEAD")
  _git(work, "checkout", head_sha)

  res = gh.commit_and_push_repo(str(work))
  assert res.status == "error"
  assert "Detached HEAD" in (res.error or "")


def test_get_website_repo_paths_and_cli(tmp_path: Path):
  gh = _load_helper()
  # Simulate gitland/subhashita/subhAShita.github.io and gitland/vishvAsa/new_site
  subh_path = tmp_path / "subhashita" / "subhAShita.github.io"
  subh_path.mkdir(parents=True)
  _git(subh_path, "init", "-q")

  extra_site = tmp_path / "vishvAsa" / "new_site"
  extra_site.mkdir(parents=True)
  _git(extra_site, "init", "-q")

  paths = gh.get_website_repo_paths(git_base=str(tmp_path))
  assert str(subh_path) in paths
  assert str(extra_site) in paths

  filtered = gh.get_website_repo_paths(git_base=str(tmp_path), repos=["new_site"])
  assert filtered == [str(extra_site)]

  rc = gh.main(["status-websites", "--git-base", str(tmp_path), "--no-fetch", "--repo", "new_site"])
  # Detached/empty unborn repo without remote yields error exit 1 cleanly
  assert rc in (0, 1)


def test_get_all_repo_paths_includes_doc_curation_and_dicts(tmp_path: Path):
  gh = _load_helper()
  doc_cur = tmp_path / "sanskrit-coders" / "doc_curation"
  doc_cur.mkdir(parents=True)
  _git(doc_cur, "init", "-q")

  dicts_repo = tmp_path / "indic-dict" / "dicts" / "stardict-sanskrit"
  dicts_repo.mkdir(parents=True)
  _git(dicts_repo, "init", "-q")

  site_repo = tmp_path / "vishvAsa" / "notes"
  site_repo.mkdir(parents=True)
  _git(site_repo, "init", "-q")

  vvasuki_extra = tmp_path / "vvasuki-git" / "extra_repo"
  vvasuki_extra.mkdir(parents=True)
  _git(vvasuki_extra, "init", "-q")

  all_paths = gh.get_all_repo_paths(git_base=str(tmp_path))
  assert str(doc_cur) in all_paths
  assert str(dicts_repo) in all_paths
  assert str(site_repo) in all_paths
  assert str(vvasuki_extra) in all_paths
  assert str(doc_cur) not in gh.get_website_repo_paths(git_base=str(tmp_path))


def test_staged_and_unstaged_deleted_directories(tmp_path: Path):
  import shutil
  gh = _load_helper()
  work, bare = _init_repo_with_remote(tmp_path, "delrepo", branch="content")
  (work / "dir_staged").mkdir()
  (work / "dir_staged" / "a.md").write_text("a\n", encoding="utf-8")
  (work / "dir_unstaged").mkdir()
  (work / "dir_unstaged" / "b.md").write_text("b\n", encoding="utf-8")
  _git(work, "add", "dir_staged", "dir_unstaged")
  _git(work, "commit", "-m", "Add dirs")
  _git(work, "push", "origin", "content")

  # Staged deletion of an entire directory (leaves `D  dir_staged/a.md`, dir gone from disk)
  _git(work, "rm", "-r", "dir_staged")
  # Unstaged deletion of an entire directory (leaves ` D dir_unstaged/b.md`, dir gone from disk)
  shutil.rmtree(work / "dir_unstaged")

  res = gh.commit_and_push_repo(str(work), commit_message="Delete dirs")
  assert res.status == "updated"
  assert res.pushed is True
  assert _git(work, "status", "--porcelain") == ""
  assert _git(work, "rev-parse", "HEAD") == _git(bare, "rev-parse", "content")


def test_refuses_behind_or_rewinding_submodule_gitlink(tmp_path: Path):
  gh = _load_helper()
  sub_work, sub_bare = _init_repo_with_remote(tmp_path, "sub", branch="master")
  parent_work, _ = _init_repo_with_remote(tmp_path, "parent", branch="master")
  _git(parent_work, "submodule", "add", "-b", "master", str(sub_bare), "sub")
  _git(parent_work, "commit", "-m", "Add sub")
  _git(parent_work, "push", "origin", "master")

  # Advance submodule, push, and update parent to newer submodule SHA
  (sub_work / "v2.md").write_text("v2\n", encoding="utf-8")
  _git(sub_work, "add", "v2.md")
  _git(sub_work, "commit", "-m", "v2")
  _git(sub_work, "push", "origin", "master")
  _git(parent_work / "sub", "pull", "--ff-only", "origin", "master")
  _git(parent_work, "add", "sub")
  _git(parent_work, "commit", "-m", "Bump sub to v2")
  _git(parent_work, "push", "origin", "master")

  # Reset the submodule checkout back by 1 commit (simulating an unpulled/stale submodule)
  _git(parent_work / "sub", "reset", "--hard", "HEAD~1")
  res = gh.commit_and_push_repo(str(parent_work), fetch=False)
  assert res.status == "clean"
  assert any("Skipping submodule gitlink 'sub'" in w for w in res.warnings)


def test_transform_workflow_text_upgrades_active_lines_only():
  gh = _load_helper()
  src = (
    "steps:\n"
    "  # uses: actions/checkout@master\n"
    "  - uses: actions/checkout@master\n"
    "  - uses: actions/setup-python@v5\n"
    "  - uses: peaceiris/actions-hugo@v2\n"
    "    with:\n"
    '      hugo-version: "0.143.1"\n'
    "  - uses: peaceiris/actions-gh-pages@v3\n"
    "  - uses: actions/setup-java@v2\n"
  )
  out, changes = gh.transform_workflow_text(src, hugo_version="0.170.1")
  assert "# uses: actions/checkout@master" in out
  assert "- uses: actions/checkout@v7" in out
  assert "- uses: actions/setup-python@v7" in out
  assert "- uses: peaceiris/actions-hugo@v3" in out
  assert 'hugo-version: "0.170.1"' in out
  assert "- uses: peaceiris/actions-gh-pages@v4" in out
  # setup-java@v2 is intentionally preserved (v3+ requires distribution)
  assert "- uses: actions/setup-java@v2" in out
  assert len(changes) == 5


def test_audit_and_upgrade_workflows_commits_only_workflow_files(tmp_path: Path):
  gh = _load_helper()
  work, bare = _init_repo_with_remote(tmp_path, "wf_repo", branch="master")
  wf_dir = work / ".github" / "workflows"
  wf_dir.mkdir(parents=True)
  wf_file = wf_dir / "build.yml"
  wf_file.write_text(
    "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-python@v5\n",
    encoding="utf-8",
  )
  _git(work, "add", ".github/workflows/build.yml")
  _git(work, "commit", "-m", "Add workflow")
  _git(work, "push", "origin", "master")

  # Create an unrelated dirty & staged file that must NOT be swept into the workflow commit
  (work / "README.md").write_text("# modified locally\n", encoding="utf-8")
  (work / "staged_note.txt").write_text("user staged work\n", encoding="utf-8")
  _git(work, "add", "staged_note.txt")

  rep = gh.audit_workflows([str(work)])
  assert rep.repo_count == 1
  assert rep.workflow_file_count == 1
  assert len(rep.outdated_files) == 1

  # Dry run leaves file unchanged
  dry = gh.upgrade_workflows([str(work)], apply=False, push=False)
  assert [r.status for r in dry] == ["dry_run"]
  assert "actions/checkout@v4" in wf_file.read_text(encoding="utf-8")

  # Apply + push commits ONLY .github/workflows/build.yml
  pushed = gh.upgrade_workflows([str(work)], apply=True, push=True, max_workers=1)
  assert [r.status for r in pushed] == ["pushed"]
  assert "actions/checkout@v7" in wf_file.read_text(encoding="utf-8")
  assert "actions/setup-python@v7" in wf_file.read_text(encoding="utf-8")
  committed = _git(work, "show", "--name-only", "--pretty=format:", "HEAD").splitlines()
  assert committed == [".github/workflows/build.yml"]
  # Unrelated user edits remain intact in index/worktree
  st = _git(work, "status", "--porcelain")
  assert "A  staged_note.txt" in st
  assert "M README.md" in st

