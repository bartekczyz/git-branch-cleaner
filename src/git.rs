//! Running git in the chosen repository (host glue).

use crate::messages::{FORCE_TITLE, force_body};
use crate::model::{BranchRow, build_rows};
use crate::refs::{self, failure_message, succeeded};
use crate::report::Outcome;
use openidea_plugin::host::{self, Command};
use openidea_plugin::{Error, ProcessOutput, Project, Task};
use std::collections::{BTreeMap, BTreeSet};

/// git in one repository; runs as `git -C <root> …` in the project.
pub struct Git<'a> {
    project: &'a Project,
    root: &'a str,
}

impl<'a> Git<'a> {
    pub fn new(project: &'a Project, root: &'a str) -> Self {
        Self { project, root }
    }

    /// Runs `git -C <root> <args>`. `Err` is a host error (not granted, cancelled…);
    /// a failing git is `Ok` with a non-zero status.
    pub fn run(&self, args: &[&str]) -> Result<ProcessOutput, Error> {
        self.run_with_input(args, None)
    }

    /// [`Self::run`] with `stdin` as the process's input.
    pub fn run_with_input(&self, args: &[&str], stdin: Option<&str>) -> Result<ProcessOutput, Error> {
        let cmd = Command::new("git").arg("-C").arg(self.root).args(args.iter().copied());
        host::run_command(&cmd, Some(self.project), stdin)
    }

    /// stdout of a successful run. `None` when git failed or the host refused or
    /// limited it (e.g. too much output); only a cancel is an error.
    fn output(&self, args: &[&str], stdin: Option<&str>) -> Result<Option<String>, Error> {
        match self.run_with_input(args, stdin) {
            Ok(out) if succeeded(&out) => Ok(Some(out.stdout)),
            Err(Error::Cancelled) => Err(Error::Cancelled),
            _ => Ok(None),
        }
    }
}

/// Plain `git diff` / `git log -p` output whatever the user's config says, so patch ids
/// of both sides are computed alike.
const PLAIN_DIFF: [&str; 3] = ["--no-color", "--no-ext-diff", "--no-textconv"];

/// Why the branch list could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// git did not run; what went wrong.
    GitMissing(String),
    GitUnsupported,
    /// A git command failed or printed something unexpected.
    Failed(String),
    /// A host error to return as is (`Denied`, `Cancelled`).
    Host(Error),
}

impl From<Error> for LoadError {
    fn from(e: Error) -> Self {
        Self::Host(e)
    }
}

/// Checks git, lists the candidates and which of them are not merged into HEAD.
pub fn load(git: &Git, task: &Task) -> Result<Vec<BranchRow>, LoadError> {
    let version = match git.run(&["version"]) {
        Ok(out) if succeeded(&out) => out.stdout,
        Ok(out) => return Err(LoadError::GitMissing(failure_message(&out))),
        Err(e @ (Error::Denied(_) | Error::Cancelled)) => return Err(LoadError::Host(e)),
        Err(e) => return Err(LoadError::GitMissing(e.to_string())),
    };
    if !refs::parse_git_version(&version).is_some_and(refs::is_supported) {
        return Err(LoadError::GitUnsupported);
    }
    step(task, 1)?;
    let listing = git.run(&["for-each-ref", refs::BRANCH_FORMAT, "refs/heads"])?;
    if !succeeded(&listing) {
        return Err(LoadError::Failed(failure_message(&listing)));
    }
    let branches = refs::parse_branches(&listing.stdout).map_err(LoadError::Failed)?;
    let prunable = prunable_worktrees(git, &branches)?;
    let names = refs::candidate_names(&branches, &prunable);
    let stale = branches.iter().filter(|b| b.has_stale_worktree(&prunable)).map(|b| b.name.clone()).collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    step(task, 2)?;
    let unmerged = git.run(&["for-each-ref", "--no-merged=HEAD", refs::REFNAME_FORMAT, "refs/heads"])?;
    if !succeeded(&unmerged) {
        return Err(LoadError::Failed(failure_message(&unmerged)));
    }
    let unmerged = refs::parse_ref_names(&unmerged.stdout).map_err(LoadError::Failed)?;
    let suspects: Vec<&String> = names.iter().filter(|n| unmerged.contains(*n)).collect();
    let (mut squashed, mut head_ids) = (BTreeSet::new(), BTreeMap::new());
    for (i, name) in suspects.iter().enumerate() {
        if task.is_cancelled() {
            return Err(LoadError::Host(Error::Cancelled));
        }
        task.report(i as u32, Some(suspects.len() as u32), Some(name));
        if is_squash_merged(git, name, &mut head_ids)? {
            squashed.insert((*name).clone());
        }
    }
    Ok(build_rows(names, &unmerged, &squashed, &stale))
}

/// Paths of the worktrees whose folder is gone, when a branch is checked out in a
/// worktree other than this one. Empty when git cannot tell (those stay hidden).
fn prunable_worktrees(git: &Git, branches: &[refs::LocalBranch]) -> Result<BTreeSet<String>, Error> {
    if !branches.iter().any(|b| !b.is_head && !b.worktree.is_empty()) {
        return Ok(BTreeSet::new());
    }
    let list = git.output(&["worktree", "list", "--porcelain"], None)?;
    Ok(list.as_deref().map(refs::parse_prunable_worktrees).unwrap_or_default())
}

/// `git worktree prune`: forgets worktrees whose folder is gone, so their branches can
/// be deleted. `Err` is what to tell the user.
pub fn prune_worktrees(git: &Git) -> Result<(), String> {
    match git.run(&["worktree", "prune"]) {
        Ok(out) if succeeded(&out) => Ok(()),
        Ok(out) => Err(failure_message(&out)),
        Err(e) => Err(e.to_string()),
    }
}

fn step(task: &Task, done: u32) -> Result<(), LoadError> {
    if task.is_cancelled() {
        return Err(LoadError::Host(Error::Cancelled));
    }
    task.report(done, Some(3), None);
    Ok(())
}

/// Whether the changes of `name`, which HEAD does not reach, are on HEAD anyway: its
/// diff from the merge base has the patch id of a HEAD commit since that base (a squash
/// merge), or is empty. Read-only; any failure answers `false` (the branch stays
/// unchecked and deleting it asks first). `head_ids` caches HEAD's patch ids per base.
fn is_squash_merged(
    git: &Git,
    name: &str,
    head_ids: &mut BTreeMap<String, Option<BTreeSet<String>>>,
) -> Result<bool, Error> {
    let full = format!("refs/heads/{name}");
    let Some(base) = git.output(&["merge-base", "HEAD", &full], None)? else { return Ok(false) };
    let base = base.trim().to_owned();
    if !refs::is_object_id(&base) {
        return Ok(false);
    }
    let diff_args = [&["diff"][..], &PLAIN_DIFF, &[&base, &full]].concat();
    let Some(diff) = git.output(&diff_args, None)? else { return Ok(false) };
    if diff.is_empty() {
        return Ok(true);
    }
    let Some(id) = git.output(&["patch-id", "--stable"], Some(&diff))?.as_deref().and_then(refs::parse_patch_id) else {
        return Ok(false);
    };
    if !head_ids.contains_key(&base) {
        let ids = head_patch_ids(git, &base)?;
        head_ids.insert(base.clone(), ids);
    }
    Ok(head_ids[&base].as_ref().is_some_and(|ids| ids.contains(&id)))
}

/// Patch ids of HEAD's commits since `base`; `None` when git fails.
fn head_patch_ids(git: &Git, base: &str) -> Result<Option<BTreeSet<String>>, Error> {
    let range = format!("{base}..HEAD");
    let log_args = [&["log", "-p"][..], &PLAIN_DIFF, &["--format=commit%x20%H", &range]].concat();
    let Some(log) = git.output(&log_args, None)? else { return Ok(None) };
    let ids = git.output(&["patch-id", "--stable"], Some(&log))?;
    Ok(ids.as_deref().map(refs::parse_patch_ids))
}

/// Deletes one branch: `git branch -d`; when git refuses, a `squashed` branch (see
/// [`crate::model::Merged::Squashed`]) is deleted with `git branch -D` right away, any
/// other one only when it is not merged into HEAD and the user confirms.
pub fn delete_branch(git: &Git, name: &str, squashed: bool) -> Result<Outcome, Error> {
    let full = format!("refs/heads/{name}");
    let failed = |reason: String| Outcome::Failed { name: name.to_owned(), reason };
    let tip = git.run(&["rev-parse", "--verify", "--quiet", &full])?;
    if !succeeded(&tip) {
        return Ok(failed("branch not found".to_owned()));
    }
    let sha = tip.stdout.trim().to_owned();
    let safe = git.run(&["branch", "-d", name])?;
    if succeeded(&safe) {
        return Ok(Outcome::Deleted { name: name.to_owned(), sha, forced: false });
    }
    if squashed {
        // Merged by a squash merge: `-d` cannot see that, but nothing is lost.
        let forced = git.run(&["branch", "-D", name])?;
        return Ok(if succeeded(&forced) {
            Outcome::Deleted { name: name.to_owned(), sha, forced: false }
        } else {
            failed(failure_message(&forced))
        });
    }
    // Exit status 1: not an ancestor of HEAD, so `-d` refused it as not fully merged.
    let ancestor = git.run(&["merge-base", "--is-ancestor", &full, "HEAD"])?;
    if ancestor.status != Some(1) {
        return Ok(failed(failure_message(&safe)));
    }
    if !host::confirm(FORCE_TITLE, &force_body(name))? {
        return Ok(Outcome::Skipped { name: name.to_owned() });
    }
    let forced = git.run(&["branch", "-D", name])?;
    Ok(if succeeded(&forced) {
        Outcome::Deleted { name: name.to_owned(), sha, forced: true }
    } else {
        failed(failure_message(&forced))
    })
}
