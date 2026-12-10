//! Checks the git formats and parsing against the real git on this machine, in a
//! throw-away repository. Skipped when git is not installed.

use git_branch_cleaner::refs::{BRANCH_FORMAT, REFNAME_FORMAT, candidate_names, parse_branches, parse_ref_names};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Repository-locating variables (`git rev-parse --local-env-vars`) that git sets for
/// hooks and `rebase --exec`; inherited, they would point the commands at the outer repo.
const REPO_ENV: &[&str] = &[
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// Runs git in `dir`, isolated from the user's and the system's git config and from
/// any repository inherited through the environment.
fn git(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new("git");
    for var in REPO_ENV {
        command.env_remove(var);
    }
    command
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .expect("git runs")
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = git(dir, args);
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn scratch() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("gbc-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("repo")).unwrap();
    dir
}

#[test]
fn formats_and_parsing_match_real_git() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("git is not installed; skipped");
        return;
    }
    let base = scratch();
    let repo = base.join("repo");
    ok(&repo, &["init", "-q", "-b", "main"]);
    ok(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
    ok(&repo, &["remote", "add", "origin", "https://example.invalid/repo.git"]);
    for name in ["local", "gone", "live", "in-worktree", "unmerged"] {
        ok(&repo, &["branch", name]);
    }
    // `gone` tracks a remote branch that no longer exists; `live` one that does.
    ok(&repo, &["config", "branch.gone.remote", "origin"]);
    ok(&repo, &["config", "branch.gone.merge", "refs/heads/gone"]);
    ok(&repo, &["update-ref", "refs/remotes/origin/live", "HEAD"]);
    ok(&repo, &["config", "branch.live.remote", "origin"]);
    ok(&repo, &["config", "branch.live.merge", "refs/heads/live"]);
    ok(&repo, &["worktree", "add", "-q", base.join("wt").to_str().unwrap(), "in-worktree"]);
    ok(&repo, &["checkout", "-q", "unmerged"]);
    ok(&repo, &["commit", "-q", "--allow-empty", "-m", "only on unmerged"]);
    ok(&repo, &["checkout", "-q", "main"]);

    let listing = ok(&repo, &["for-each-ref", BRANCH_FORMAT, "refs/heads"]);
    let branches = parse_branches(&listing).unwrap();
    let main = branches.iter().find(|b| b.name == "main").unwrap();
    assert!(main.is_head && !main.worktree.is_empty(), "{main:?}");
    let gone = branches.iter().find(|b| b.name == "gone").unwrap();
    assert_eq!((gone.upstream.as_str(), gone.track.as_str()), ("refs/remotes/origin/gone", "[gone]"));
    let live = branches.iter().find(|b| b.name == "live").unwrap();
    assert_eq!((live.upstream.as_str(), live.track.as_str()), ("refs/remotes/origin/live", ""));
    assert_eq!(candidate_names(&branches), vec!["gone", "local", "unmerged"]);

    let unmerged = parse_ref_names(&ok(&repo, &["for-each-ref", "--no-merged=HEAD", REFNAME_FORMAT, "refs/heads"]));
    assert_eq!(unmerged.unwrap().into_iter().collect::<Vec<_>>(), vec!["unmerged"]);

    // What the delete flow relies on: `-d` refuses an unmerged branch with status 1,
    // and `merge-base --is-ancestor` tells that case apart with status 1.
    assert_eq!(git(&repo, &["branch", "-d", "unmerged"]).status.code(), Some(1));
    assert_eq!(git(&repo, &["merge-base", "--is-ancestor", "refs/heads/unmerged", "HEAD"]).status.code(), Some(1));
    assert_eq!(git(&repo, &["merge-base", "--is-ancestor", "refs/heads/local", "HEAD"]).status.code(), Some(0));
    assert_eq!(git(&repo, &["branch", "-d", "in-worktree"]).status.code(), Some(1), "checked out elsewhere");

    std::fs::remove_dir_all(&base).ok();
}
