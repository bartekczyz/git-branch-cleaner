//! Running git in the chosen repository (host glue).

use crate::messages::{FORCE_TITLE, force_body};
use crate::model::{BranchRow, build_rows};
use crate::refs::{self, failure_message, succeeded};
use crate::report::Outcome;
use openidea_plugin::host::{self, Command};
use openidea_plugin::{Error, ProcessOutput, Project, Task};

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
        let cmd = Command::new("git").arg("-C").arg(self.root).args(args.iter().copied());
        host::run_command(&cmd, Some(self.project), None)
    }
}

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
    let names = refs::candidate_names(&branches);
    if names.is_empty() {
        return Ok(Vec::new());
    }
    step(task, 2)?;
    let unmerged = git.run(&["for-each-ref", "--no-merged=HEAD", refs::REFNAME_FORMAT, "refs/heads"])?;
    if !succeeded(&unmerged) {
        return Err(LoadError::Failed(failure_message(&unmerged)));
    }
    let unmerged = refs::parse_ref_names(&unmerged.stdout).map_err(LoadError::Failed)?;
    Ok(build_rows(names, &unmerged))
}

fn step(task: &Task, done: u32) -> Result<(), LoadError> {
    if task.is_cancelled() {
        return Err(LoadError::Host(Error::Cancelled));
    }
    task.report(done, Some(3), None);
    Ok(())
}

/// Deletes one branch: `git branch -d`; when git refuses because the branch is not
/// merged into HEAD, asks, then `git branch -D`.
pub fn delete_branch(git: &Git, name: &str) -> Result<Outcome, Error> {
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
