//! Verify `curation_utils` packaging and tests in a clean CI-like venv.
//!
//! Builds a wheel, installs it into an isolated venv without editable sister-repo
//! checkouts or `extras.txt` packages, verifies wheel imports from outside the
//! repository checkout, and runs pytest against the bare install and full suite.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::Parser;

const WHEEL_VERIFY_SCRIPT: &str = r#"
import importlib, pathlib, pkgutil, curation_utils
pkg_dir = pathlib.Path(curation_utils.__file__).resolve().parent
assert "site-packages" in str(pkg_dir), f"Expected site-packages, got {pkg_dir}"
count = 0
for info in pkgutil.walk_packages(curation_utils.__path__, curation_utils.__name__ + "."):
    importlib.import_module(info.name)
    count += 1
print(f"Verified bare wheel install ({count} modules) at {pkg_dir}")
"#;

#[derive(Parser)]
#[command(
  name = "verify_clean_ci",
  about = "Verify curation_utils packaging and tests in a clean CI-like venv."
)]
struct Cli {
  /// Optional path to create/reuse an isolated venv (deleted if omitted).
  #[arg(long)]
  venv_dir: Option<PathBuf>,
  /// Skip checking editable sister packages against PyPI.
  #[arg(long)]
  skip_sister_check: bool,
  /// Only verify lint, wheel build, bare imports, and bare pytest subset.
  #[arg(long)]
  skip_full_pytest: bool,
  /// Python interpreter to use when creating the wheel and venv.
  #[arg(long)]
  python: Option<PathBuf>,
}

struct TempWorkDir {
  path: PathBuf,
  keep: bool,
}

impl Drop for TempWorkDir {
  fn drop(&mut self) {
    if !self.keep {
      let _ = fs::remove_dir_all(&self.path);
    }
  }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
  let path_var = env::var_os("PATH")?;
  for dir in env::split_paths(&path_var) {
    let cand = dir.join(name);
    if cand.is_file() {
      return Some(cand);
    }
  }
  None
}

fn find_repo_root() -> PathBuf {
  if let Ok(cwd) = env::current_dir() {
    for anc in cwd.ancestors() {
      if anc.join("pyproject.toml").is_file() && anc.join("Cargo.toml").is_file() {
        return anc.to_path_buf();
      }
    }
  }
  PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn resolve_python(explicit: Option<PathBuf>) -> PathBuf {
  if let Some(p) = explicit {
    return p;
  }
  if let Ok(venv) = env::var("VIRTUAL_ENV") {
    let p = PathBuf::from(venv).join("bin").join("python");
    if p.is_file() {
      return p;
    }
  }
  let home_venv = PathBuf::from("/home/vvasuki/gitland/python_venv/bin/python");
  if home_venv.is_file() {
    return home_venv;
  }
  find_in_path("python3")
    .or_else(|| find_in_path("python"))
    .unwrap_or_else(|| PathBuf::from("python3"))
}

fn clean_env() -> Vec<(String, String)> {
  let mut out: Vec<(String, String)> = env::vars()
    .filter(|(k, _)| {
      !matches!(
        k.as_str(),
        "PYTHONPATH"
          | "GIT_AUTHOR_NAME"
          | "GIT_AUTHOR_EMAIL"
          | "GIT_COMMITTER_NAME"
          | "GIT_COMMITTER_EMAIL"
      )
    })
    .collect();
  out.push(("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()));
  out.push(("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()));
  out
}

fn run_cmd(prog: &Path, args: &[&str], cwd: &Path, envs: Option<&[(String, String)]>) -> Result<(), String> {
  println!("+ {} {}", prog.display(), args.join(" "));
  let mut cmd = Command::new(prog);
  cmd.args(args).current_dir(cwd);
  if let Some(e) = envs {
    cmd.env_clear();
    for (k, v) in e {
      cmd.env(k, v);
    }
  }
  let status = cmd
    .status()
    .map_err(|err| format!("failed to spawn {}: {err}", prog.display()))?;
  if !status.success() {
    return Err(format!(
      "command failed with exit code {:?}: {} {}",
      status.code(),
      prog.display(),
      args.join(" ")
    ));
  }
  Ok(())
}

fn run_all(args: Cli) -> Result<(), String> {
  let repo_root = find_repo_root();
  let python_bin = resolve_python(args.python);

  if let Some(ruff) = find_in_path("ruff") {
    run_cmd(
      &ruff,
      &["check", "--select", "E9,F63,F7,F82", "curation_utils", "tests"],
      &repo_root,
      None,
    )?;
  } else {
    println!("Note: ruff not found on PATH; skipping lint step.");
  }

  let _ = args.skip_sister_check;

  let envs = clean_env();
  let work = if let Some(vdir) = args.venv_dir {
    let abs = if vdir.is_absolute() {
      vdir
    } else {
      env::current_dir().unwrap_or_default().join(vdir)
    };
    fs::create_dir_all(&abs).map_err(|e| format!("mkdir {}: {e}", abs.display()))?;
    TempWorkDir {
      path: abs,
      keep: true,
    }
  } else {
    let p = env::temp_dir().join(format!("curation_utils_ci_{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    TempWorkDir {
      path: p,
      keep: false,
    }
  };

  let wheel_dir = work.path.join("wheels");
  fs::create_dir_all(&wheel_dir).map_err(|e| format!("mkdir wheels: {e}"))?;
  let venv_dir = work.path.join("venv");

  let _ = fs::remove_dir_all(repo_root.join("build"));
  let wheel_dir_s = wheel_dir.to_string_lossy().to_string();
  run_cmd(
    &python_bin,
    &["-m", "pip", "wheel", "--no-deps", "-w", &wheel_dir_s, "."],
    &repo_root,
    Some(&envs),
  )?;

  let wheel_path = fs::read_dir(&wheel_dir)
    .map_err(|e| format!("read wheels dir: {e}"))?
    .filter_map(|e| e.ok())
    .map(|e| e.path())
    .find(|p| {
      p.file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.starts_with("curation_utils-") && s.ends_with(".whl"))
        .unwrap_or(false)
    })
    .ok_or_else(|| "No curation_utils-*.whl produced".to_string())?;

  let vpy = venv_dir.join("bin").join("python");
  if !vpy.exists() {
    let venv_s = venv_dir.to_string_lossy().to_string();
    run_cmd(&python_bin, &["-m", "venv", &venv_s], &repo_root, Some(&envs))?;
  }

  run_cmd(&vpy, &["-m", "pip", "install", "--upgrade", "pip"], &repo_root, Some(&envs))?;
  let wheel_s = wheel_path.to_string_lossy().to_string();
  run_cmd(&vpy, &["-m", "pip", "install", &wheel_s, "pytest"], &repo_root, Some(&envs))?;
  run_cmd(&vpy, &["-c", WHEEL_VERIFY_SCRIPT], Path::new("/tmp"), Some(&envs))?;
  run_cmd(
    &vpy,
    &[
      "-m",
      "pytest",
      "tests/filehelper_test.py",
      "tests/gmail_test.py",
      "tests/scraping_test.py",
      "tests/optional_deps_test.py",
    ],
    &repo_root,
    Some(&envs),
  )?;

  if !args.skip_full_pytest {
    run_cmd(&vpy, &["-m", "pytest"], &repo_root, Some(&envs))?;
  }

  Ok(())
}

fn main() -> ExitCode {
  let cli = Cli::parse();
  match run_all(cli) {
    Ok(()) => ExitCode::SUCCESS,
    Err(e) => {
      eprintln!("ERROR: {e}");
      ExitCode::FAILURE
    }
  }
}
