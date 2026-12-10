//! Running git in the chosen repository (host glue).

use crate::model::{BranchRow, build_rows};
use crate::refs::{self, failure_message, succeeded};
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
