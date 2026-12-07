"""Optional (extras-only) dependencies and packaging integrity checks.

CI runs a bare ``pip install <wheel>`` (which includes only ``requirements.txt``),
so every module under ``curation_utils`` must import cleanly without optional
``extras.txt`` packages at module load time, and pytest collection must succeed.
"""
import subprocess
import sys
import warnings
from pathlib import Path

# Optional/extras-only packages (from extras.txt and undeclared google-auth* deps):
# importing any curation_utils module must not require them at module load time.
BLOCKED_TOP_LEVELS = [
  "internetarchive",
  "googleapiclient",
  "google_auth_oauthlib",
  "google.auth",
  "google.oauth2",
  "requests_oauthlib",
  "telethon",
]

IMPORTS_MUST_WORK = [
  "curation_utils.archive_utility",
  "curation_utils.creds",
  "curation_utils.dir_helper",
  "curation_utils.file_helper",
  "curation_utils.file_helper.multi_file_reader",
  "curation_utils.google.api_helper",
  "curation_utils.google.drive",
  "curation_utils.google.gmail",
  "curation_utils.google.sheets",
  "curation_utils.list_helper",
  "curation_utils.scraping",
  "curation_utils.social._oauth",
  "curation_utils.social.instagram",
  "curation_utils.social.linkedin",
  "curation_utils.social.telegram",
  "curation_utils.social.x_post",
]

_BLOCKER_PREAMBLE = """
import sys

blocked = %r

class _Blocker:
  def find_spec(self, name, path=None, target=None):
    for b in blocked:
      if name == b or name.startswith(b + "."):
        raise ModuleNotFoundError("No module named %%r (blocked for test)" %% name)
    return None

sys.meta_path.insert(0, _Blocker())
"""


def _discover_curation_utils_modules(repo_root: Path) -> list[str]:
  modules = []
  for py in sorted((repo_root / "curation_utils").rglob("*.py")):
    rel = py.relative_to(repo_root)
    parts = list(rel.with_suffix("").parts)
    if parts[-1] == "__init__":
      parts = parts[:-1]
    modules.append(".".join(parts))
  return modules


def test_imports_work_without_optional_deps():
  repo_root = Path(__file__).resolve().parent.parent
  modules = _discover_curation_utils_modules(repo_root)
  missing = sorted(set(IMPORTS_MUST_WORK) - set(modules))
  assert not missing, f"Expected modules not discovered: {missing}"

  child_script = (
    _BLOCKER_PREAMBLE % (BLOCKED_TOP_LEVELS,)
    + """
import importlib
for mod in %r:
  importlib.import_module(mod)
leaked = sorted(m for m in sys.modules if any(m == b or m.startswith(b + ".") for b in blocked))
assert not leaked, "blocked modules got imported: %%s" %% leaked
print("imports ok without extras:", len(%r))
"""
    % (modules, modules)
  )
  proc = subprocess.run(
    [sys.executable, "-c", child_script],
    cwd=str(repo_root),
    capture_output=True,
    text=True,
    timeout=120,
  )
  assert proc.returncode == 0, "stdout:\n%s\nstderr:\n%s" % (proc.stdout, proc.stderr)
  assert "imports ok without extras" in proc.stdout


def test_pytest_collection_without_optional_deps():
  repo_root = Path(__file__).resolve().parent.parent
  child_script = (
    _BLOCKER_PREAMBLE % (BLOCKED_TOP_LEVELS,)
    + """
import pytest
raise SystemExit(pytest.main(["--collect-only", "-q"]))
"""
  )
  proc = subprocess.run(
    [sys.executable, "-c", child_script],
    cwd=str(repo_root),
    capture_output=True,
    text=True,
    timeout=120,
  )
  assert proc.returncode == 0, "stdout:\n%s\nstderr:\n%s" % (proc.stdout, proc.stderr)


def test_package_structure_and_syntax():
  repo_root = Path(__file__).resolve().parent.parent
  pkg_root = repo_root / "curation_utils"
  missing_inits = []
  for py in sorted(pkg_root.rglob("*.py")):
    if "__pycache__" in py.parts:
      continue
    cur = py.parent
    while cur != repo_root:
      if not (cur / "__init__.py").exists():
        missing_inits.append((str(py.relative_to(repo_root)), str(cur.relative_to(repo_root))))
        break
      cur = cur.parent
  assert not missing_inits, f"Directories missing __init__.py: {missing_inits}"

  syntax_problems = []
  with warnings.catch_warnings():
    warnings.simplefilter("error", SyntaxWarning)
    for root_name in ("curation_utils", "tests"):
      for py in sorted((repo_root / root_name).rglob("*.py")):
        try:
          compile(py.read_text(encoding="utf-8"), str(py), "exec")
        except SyntaxError as exc:
          syntax_problems.append(f"{py.relative_to(repo_root)}: {exc}")
  assert not syntax_problems, "Syntax errors or warnings:\n" + "\n".join(syntax_problems)


def test_ci_workflow_checks_wheel_and_lint():
  workflow = Path(__file__).resolve().parent.parent / ".github/workflows/pythonpackage.yml"
  text = workflow.read_text(encoding="utf-8")
  assert "ruff check" in text
  assert "working-directory: /tmp" in text
  test_step = text.split("Test with pytest", 1)[1]
  assert "requests-oauthlib" in test_step
