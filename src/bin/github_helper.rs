//! CLI entrypoint for `github_helper` (Git/GitHub helper for website and curation repos).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

use curation_utils::github_helper::{
  audit_workflows, force_site_rebuild, format_sync_summary, format_theme_update_summary,
  format_workflow_audit, format_workflow_upgrade_summary, get_all_repo_paths,
  get_website_repo_paths, pull_all, push_all_repos, push_all_websites, push_commits_one_by_one,
  update_theme_submodules, upgrade_workflows, HugoCheckMode, SyncStatus, ThemeUpdateOptions,
  ThemeUpdateStatus, WorkflowUpgradeStatus, DEFAULT_ACTION_UPGRADES, DEFAULT_THEME_SUBMODULE_PATH,
  GIT_BASE,
};

#[derive(Parser)]
#[command(
  name = "github_helper",
  about = "Git/GitHub helper for website and curation repos."
)]
struct Cli {
  #[command(subcommand)]
  command: Commands,
}

#[derive(Args)]
struct RepoFilterArgs {
  /// Base gitland directory
  #[arg(long, default_value = GIT_BASE)]
  git_base: PathBuf,
  /// Filter by group/org (repeatable)
  #[arg(long = "group")]
  groups: Vec<String>,
  /// Filter by repo name, group/repo, or path (repeatable)
  #[arg(long = "repo")]
  repos: Vec<String>,
}

#[derive(Args)]
struct PushArgs {
  #[command(flatten)]
  filter: RepoFilterArgs,
  /// Commit message (default: contextual)
  #[arg(short = 'm', long = "message")]
  message: Option<String>,
  /// Inspect and print planned actions without modifying repos
  #[arg(long)]
  dry_run: bool,
  /// Skip git fetch before comparing with upstream
  #[arg(long)]
  no_fetch: bool,
  /// Do not rebase if diverged from upstream
  #[arg(long)]
  no_rebase: bool,
  /// Push pending commits one by one
  #[arg(long)]
  one_by_one: bool,
  /// Do not stage untracked files
  #[arg(long)]
  skip_untracked: bool,
  /// Also commit/push themes/ submodule if dirty
  #[arg(long)]
  include_themes: bool,
}

#[derive(Args)]
struct StatusArgs {
  #[command(flatten)]
  filter: RepoFilterArgs,
  /// Skip git fetch before comparing with upstream
  #[arg(long)]
  no_fetch: bool,
}

#[derive(Clone, ValueEnum)]
enum WorkflowScope {
  Websites,
  All,
}

#[derive(Clone, ValueEnum)]
enum HugoCheckCli {
  Default,
  All,
  None,
}

impl From<HugoCheckCli> for HugoCheckMode {
  fn from(v: HugoCheckCli) -> Self {
    match v {
      HugoCheckCli::Default => HugoCheckMode::Default,
      HugoCheckCli::All => HugoCheckMode::All,
      HugoCheckCli::None => HugoCheckMode::None,
    }
  }
}

#[derive(Args)]
struct WorkflowArgs {
  #[command(flatten)]
  filter: RepoFilterArgs,
  /// Repo set to scan
  #[arg(long, value_enum, default_value_t = WorkflowScope::Websites)]
  scope: WorkflowScope,
  /// Target Hugo version to enforce in workflows (e.g. 0.170.1)
  #[arg(long)]
  hugo_version: Option<String>,
  /// Additional literal replacement OLD=NEW on non-comment lines (repeatable)
  #[arg(long = "replace")]
  replacements: Vec<String>,
  /// Skip built-in Node 24 action version upgrades
  #[arg(long)]
  no_default_actions: bool,
}

#[derive(Subcommand)]
enum Commands {
  /// Commit and push website repos (including static/content submodules).
  PushWebsites(PushArgs),
  /// Commit and push all website and regular repos (including doc_curation).
  PushAll(PushArgs),
  /// Dry-run status summary across website repos and submodules.
  StatusWebsites(StatusArgs),
  /// Dry-run status summary across all website and regular repos.
  StatusAll(StatusArgs),
  /// Push pending commits in a repo one by one.
  PushOneByOne {
    /// Path to git repository or submodule
    repo_path: PathBuf,
    #[arg(long)]
    remote: Option<String>,
    #[arg(long)]
    branch: Option<String>,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    no_confirm: bool,
  },
  /// Run git pull --recurse-submodules in submodule repos.
  PullAll {
    #[arg(long = "sub-dir")]
    sub_dirs: Vec<String>,
    #[arg(long, default_value = GIT_BASE)]
    git_base: PathBuf,
  },
  /// Audit GitHub Actions workflows across website or all repos.
  AuditWorkflows(WorkflowArgs),
  /// Upgrade GitHub Actions versions/Hugo version across repos.
  UpgradeWorkflows {
    #[command(flatten)]
    wf: WorkflowArgs,
    /// Write workflow edits to disk (default: dry-run)
    #[arg(long)]
    apply: bool,
    /// Commit --only .github/workflows and push (implies --apply)
    #[arg(long)]
    push: bool,
    /// Skip git fetch before pushing
    #[arg(long)]
    no_fetch: bool,
    /// Allow pushing even if branch already has unpushed commits
    #[arg(long)]
    allow_ahead: bool,
    /// Commit message for workflow updates
    #[arg(short = 'm', long = "message")]
    message: Option<String>,
    /// Max concurrent site workers
    #[arg(long, default_value_t = 8)]
    workers: usize,
  },
  /// Create empty commits across website repos to trigger CI rebuilds.
  ForceRebuild {
    #[arg(long, default_value = GIT_BASE)]
    git_base: PathBuf,
  },
  /// Roll out theme submodule updates across website repos.
  UpdateThemeSubmodules {
    #[command(flatten)]
    filter: RepoFilterArgs,
    /// Theme submodule path relative to each site repo
    #[arg(long, default_value = DEFAULT_THEME_SUBMODULE_PATH)]
    theme_path: String,
    /// Target SHA or ref (default: HEAD of canonical notes theme checkout)
    #[arg(long)]
    target: Option<String>,
    /// Canonical theme checkout path (default: <git_base>/vishvAsa/notes/themes/sanskrit-documentation-theme-hugo)
    #[arg(long)]
    canonical_theme: Option<PathBuf>,
    /// Apply submodule updates and commit --only (default: dry-run)
    #[arg(long)]
    apply: bool,
    /// Commit --only and push (implies --apply)
    #[arg(long)]
    push: bool,
    /// Skip git fetch before checking/updating
    #[arg(long)]
    no_fetch: bool,
    /// Allow pushing even if branch already has unpushed commits
    #[arg(long)]
    allow_ahead: bool,
    /// Hugo build spot-check mode before committing
    #[arg(long, value_enum, default_value_t = HugoCheckCli::Default)]
    hugo_check: HugoCheckCli,
    /// Commit message for theme submodule update
    #[arg(short = 'm', long = "message")]
    message: Option<String>,
    /// Max concurrent site workers
    #[arg(long, default_value_t = 4)]
    workers: usize,
  },
  /// Mark unread GitHub Actions breakage emails as read if the latest completed run succeeded.
  ClearFixedCiEmails {
    /// Maximum unread failure emails to inspect
    #[arg(long, default_value_t = 50)]
    limit: u32,
    /// Check workflow status without modifying Gmail labels
    #[arg(long)]
    dry_run: bool,
    /// Path to OAuth client-secrets JSON
    #[arg(long)]
    google_key: Option<String>,
    /// Path to OAuth token JSON cache
    #[arg(long)]
    token_file: Option<String>,
  },
}

fn opt_slice(v: &[String]) -> Option<&[String]> {
  if v.is_empty() {
    None
  } else {
    Some(v)
  }
}

fn parse_replacements(raw_items: &[String]) -> Result<Vec<(String, String)>, String> {
  let mut parsed = Vec::with_capacity(raw_items.len());
  for item in raw_items {
    let Some((old, new)) = item.split_once('=') else {
      return Err(format!(
        "Invalid --replace value (expected OLD=NEW): {item:?}"
      ));
    };
    parsed.push((old.to_string(), new.to_string()));
  }
  Ok(parsed)
}

fn resolve_workflow_paths(args: &WorkflowArgs) -> Vec<PathBuf> {
  let groups = opt_slice(&args.filter.groups);
  let repos = opt_slice(&args.filter.repos);
  match args.scope {
    WorkflowScope::Websites => get_website_repo_paths(&args.filter.git_base, groups, repos, true),
    WorkflowScope::All => get_all_repo_paths(&args.filter.git_base, groups, repos, true, true),
  }
}

fn run_push_or_status(
  all: bool,
  filter: &RepoFilterArgs,
  message: Option<&str>,
  dry_run: bool,
  fetch: bool,
  rebase_if_behind: bool,
  one_by_one: bool,
  skip_untracked: bool,
  include_themes: bool,
) -> i32 {
  let groups = opt_slice(&filter.groups);
  let repos = opt_slice(&filter.repos);
  let results = if all {
    push_all_repos(
      &filter.git_base,
      groups,
      repos,
      message,
      dry_run,
      fetch,
      rebase_if_behind,
      one_by_one,
      skip_untracked,
      include_themes,
    )
  } else {
    push_all_websites(
      &filter.git_base,
      groups,
      repos,
      message,
      dry_run,
      fetch,
      rebase_if_behind,
      one_by_one,
      skip_untracked,
      include_themes,
    )
  };
  println!("{}", format_sync_summary(&results, &filter.git_base));
  let has_errors = results
    .iter()
    .any(|r| matches!(r.status, SyncStatus::Error | SyncStatus::Conflict));
  if has_errors {
    1
  } else {
    0
  }
}

fn main() -> ExitCode {
  let cli = Cli::parse();
  let code = match cli.command {
    Commands::PushWebsites(a) => run_push_or_status(
      false,
      &a.filter,
      a.message.as_deref(),
      a.dry_run,
      !a.no_fetch,
      !a.no_rebase,
      a.one_by_one,
      a.skip_untracked,
      a.include_themes,
    ),
    Commands::PushAll(a) => run_push_or_status(
      true,
      &a.filter,
      a.message.as_deref(),
      a.dry_run,
      !a.no_fetch,
      !a.no_rebase,
      a.one_by_one,
      a.skip_untracked,
      a.include_themes,
    ),
    Commands::StatusWebsites(a) => run_push_or_status(
      false,
      &a.filter,
      None,
      true,
      !a.no_fetch,
      true,
      false,
      false,
      false,
    ),
    Commands::StatusAll(a) => run_push_or_status(
      true,
      &a.filter,
      None,
      true,
      !a.no_fetch,
      true,
      false,
      false,
      false,
    ),
    Commands::PushOneByOne {
      repo_path,
      remote,
      branch,
      dry_run,
      no_confirm,
    } => {
      if push_commits_one_by_one(
        &repo_path,
        remote.as_deref(),
        branch.as_deref(),
        dry_run,
        no_confirm,
      ) {
        0
      } else {
        1
      }
    }
    Commands::PullAll { sub_dirs, git_base } => pull_all(opt_slice(&sub_dirs), &git_base),
    Commands::AuditWorkflows(wf) => {
      let repls = match parse_replacements(&wf.replacements) {
        Ok(r) => r,
        Err(e) => {
          eprintln!("{e}");
          return ExitCode::from(2);
        }
      };
      let paths = resolve_workflow_paths(&wf);
      let action_upgrades: &[(&str, &str)] = if wf.no_default_actions {
        &[]
      } else {
        DEFAULT_ACTION_UPGRADES
      };
      let report = audit_workflows(&paths, action_upgrades, wf.hugo_version.as_deref(), &repls);
      println!("{}", format_workflow_audit(&report, &wf.filter.git_base));
      0
    }
    Commands::UpgradeWorkflows {
      wf,
      apply,
      push,
      no_fetch,
      allow_ahead,
      message,
      workers,
    } => {
      let repls = match parse_replacements(&wf.replacements) {
        Ok(r) => r,
        Err(e) => {
          eprintln!("{e}");
          return ExitCode::from(2);
        }
      };
      let paths = resolve_workflow_paths(&wf);
      let action_upgrades: &[(&str, &str)] = if wf.no_default_actions {
        &[]
      } else {
        DEFAULT_ACTION_UPGRADES
      };
      let results = upgrade_workflows(
        &paths,
        action_upgrades,
        wf.hugo_version.as_deref(),
        &repls,
        apply || push,
        push,
        !no_fetch,
        allow_ahead,
        message.as_deref(),
        workers,
      );
      println!(
        "{}",
        format_workflow_upgrade_summary(&results, &wf.filter.git_base)
      );
      if results
        .iter()
        .any(|r| r.status == WorkflowUpgradeStatus::Error)
      {
        1
      } else {
        0
      }
    }
    Commands::ForceRebuild { git_base } => force_site_rebuild(Path::new(&git_base)),
    Commands::UpdateThemeSubmodules {
      filter,
      theme_path,
      target,
      canonical_theme,
      apply,
      push,
      no_fetch,
      allow_ahead,
      hugo_check,
      message,
      workers,
    } => {
      let groups = opt_slice(&filter.groups);
      let repos = opt_slice(&filter.repos);
      let paths = get_website_repo_paths(&filter.git_base, groups, repos, true);
      let opts = ThemeUpdateOptions {
        theme_subpath: theme_path,
        target,
        canonical_theme_dir: canonical_theme,
        apply: apply || push,
        push,
        fetch: !no_fetch,
        allow_ahead,
        hugo_check: hugo_check.into(),
        commit_message: message,
        max_workers: workers,
      };
      let results = update_theme_submodules(&filter.git_base, &paths, &opts);
      println!("{}", format_theme_update_summary(&results, &filter.git_base));
      if results
        .iter()
        .any(|r| r.status == ThemeUpdateStatus::Error)
      {
        1
      } else {
        0
      }
    }
    Commands::ClearFixedCiEmails {
      limit,
      dry_run,
      google_key,
      token_file,
    } => {
      match curation_utils::google::gmail::GmailClient::connect(
        google_key.as_deref(),
        token_file.as_deref(),
        None,
        false,
      )
      .and_then(|client| {
        curation_utils::google::gmail::clear_fixed_ci_emails(&client, limit, dry_run, "me")
      }) {
        Ok(report) => {
          println!("{report}");
          0
        }
        Err(e) => {
          eprintln!("clear-fixed-ci-emails failed: {e}");
          1
        }
      }
    }
  };
  ExitCode::from(code as u8)
}
