//! A mock IDE with a scripted git, shared by the integration tests.
#![allow(dead_code)]

use git_branch_cleaner::BranchCleaner;
use git_branch_cleaner::git::PLAIN_DIFF;
use openidea_plugin::mock::MockHost;
use openidea_plugin::views::{Body, FieldValue, View, Views};
use openidea_plugin::{Error, ProcessOutput, RepositoryInfo};
use std::cell::RefCell;
use std::rc::Rc;

pub const ROOT: &str = "/repo";

/// One local branch of the scripted repository.
#[derive(Clone, Debug)]
pub struct FakeBranch {
    pub name: String,
    pub head: bool,
    pub upstream: String,
    pub track: String,
    pub worktree: String,
    /// Reachable from HEAD.
    pub merged: bool,
    /// Not reachable, but its changes were squash-merged into a HEAD commit.
    pub squashed: bool,
    /// Its tree equals its merge base's (no net change).
    pub empty_diff: bool,
    /// Its worktree folder is gone (`prunable` in `git worktree list`).
    pub stale_worktree: bool,
    pub sha: String,
}

pub fn branch(name: &str) -> FakeBranch {
    FakeBranch {
        name: name.into(),
        head: false,
        upstream: String::new(),
        track: String::new(),
        worktree: String::new(),
        merged: true,
        squashed: false,
        empty_diff: false,
        stale_worktree: false,
        sha: fake_sha(name),
    }
}

/// The merge base of every branch with HEAD in the scripted repository.
pub const MERGE_BASE: &str = "00000000000000000000000000000000000000bb";

/// The scripted patch id of a branch's changes.
pub fn patch_id(name: &str) -> String {
    fake_sha(name).replacen('0', "f", 1)
}

/// A distinct 40-hex object id per name: the name's bytes in hex, zero-padded on the left.
pub fn fake_sha(name: &str) -> String {
    let hex: String = name.bytes().map(|b| format!("{b:02x}")).collect();
    assert!(hex.len() <= 40, "branch name too long for a fake sha: {name}");
    format!("{hex:0>40}")
}

impl FakeBranch {
    pub fn head(mut self) -> Self {
        self.head = true;
        self.worktree = ROOT.into();
        self
    }
    pub fn upstream(mut self, upstream: &str, track: &str) -> Self {
        self.upstream = upstream.into();
        self.track = track.into();
        self
    }
    pub fn worktree(mut self, path: &str) -> Self {
        self.worktree = path.into();
        self
    }
    pub fn unmerged(mut self) -> Self {
        self.merged = false;
        self
    }
    /// Checked out in a worktree whose folder was deleted.
    pub fn stale_worktree(mut self, path: &str) -> Self {
        self.worktree = path.into();
        self.stale_worktree = true;
        self
    }
    pub fn squashed(mut self) -> Self {
        self.merged = false;
        self.squashed = true;
        self
    }
    pub fn empty_diff(mut self) -> Self {
        self.merged = false;
        self.empty_diff = true;
        self
    }
}

/// The scripted git: answers the commands the plugin runs from `branches`.
#[derive(Debug)]
pub struct FakeGit {
    pub version: String,
    pub branches: Vec<FakeBranch>,
    /// stderr of a failing `for-each-ref --no-merged=HEAD`.
    pub unmerged_error: Option<String>,
    /// Branch whose `git branch -d` fails for another reason, with this stderr.
    pub delete_error: Option<(String, String)>,
    /// Branch whose restore (`git branch <name> <sha>`) is cancelled by the host.
    pub restore_cancelled: Option<String>,
    /// Branch whose `git diff` against its merge base fails (squash check).
    pub diff_error: Option<String>,
    /// `git worktree list` fails.
    pub worktree_list_fails: bool,
    /// stderr of a failing `git worktree prune`.
    pub prune_error: Option<String>,
    /// `git worktree prune` is cancelled by the host.
    pub prune_cancelled: bool,
}

impl Default for FakeGit {
    fn default() -> Self {
        Self {
            version: "git version 2.54.0\n".into(),
            branches: Vec::new(),
            unmerged_error: None,
            delete_error: None,
            restore_cancelled: None,
            diff_error: None,
            worktree_list_fails: false,
            prune_error: None,
            prune_cancelled: false,
        }
    }
}

fn ok(stdout: String) -> Result<ProcessOutput, Error> {
    Ok(ProcessOutput { status: Some(0), stdout, stderr: String::new() })
}

fn exit(code: i32, stderr: &str) -> Result<ProcessOutput, Error> {
    Ok(ProcessOutput { status: Some(code), stdout: String::new(), stderr: stderr.into() })
}

impl FakeGit {
    fn find(&self, name: &str) -> Option<&FakeBranch> {
        self.branches.iter().find(|b| b.name == name)
    }

    fn remove(&mut self, name: &str) -> Result<ProcessOutput, Error> {
        self.branches.retain(|b| b.name != name);
        ok(format!("Deleted branch {name}.\n"))
    }

    pub fn run(&mut self, args: &[String], stdin: Option<&str>) -> Result<ProcessOutput, Error> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let ["-C", ROOT, rest @ ..] = args.as_slice() else { panic!("git without -C {ROOT}: {args:?}") };
        // `diff` / `log -p` of patches always carry PLAIN_DIFF right after the command;
        // match without it.
        let plain: Vec<&str>;
        let rest: &[&str] = match rest {
            ["diff", "--name-only", ..] => rest,
            ["diff", tail @ ..] | ["log", "-p", tail @ ..] => {
                let command = &rest[..rest.len() - tail.len()];
                let Some(tail) = tail.strip_prefix(&PLAIN_DIFF[..]) else {
                    panic!("diff without PLAIN_DIFF: {rest:?}")
                };
                plain = [command, tail].concat();
                &plain
            }
            _ => rest,
        };
        match rest {
            ["version"] => ok(self.version.clone()),
            ["for-each-ref", format, "refs/heads"] if format.starts_with("--format=%(refname)%09") => {
                let mut sorted = self.branches.clone();
                sorted.sort_by(|a, b| a.name.cmp(&b.name));
                ok(sorted
                    .iter()
                    .map(|b| {
                        let head = if b.head { "*" } else { " " };
                        format!("refs/heads/{}\t{head}\t{}\t{}\t{}\n", b.name, b.upstream, b.track, b.worktree)
                    })
                    .collect())
            }
            ["for-each-ref", "--no-merged=HEAD", "--format=%(refname)", "refs/heads"] => match &self.unmerged_error {
                Some(stderr) => exit(128, stderr),
                None => {
                    ok(self.branches.iter().filter(|b| !b.merged).map(|b| format!("refs/heads/{}\n", b.name)).collect())
                }
            },
            ["rev-parse", "--verify", "--quiet", full] => {
                match full.strip_prefix("refs/heads/").and_then(|n| self.find(n)) {
                    Some(b) => ok(format!("{}\n", b.sha)),
                    None => exit(1, ""),
                }
            }
            ["branch", "-d", name] => {
                if let Some((failing, stderr)) = &self.delete_error
                    && failing == name
                {
                    return exit(1, stderr);
                }
                match self.find(name) {
                    Some(b) if !b.worktree.is_empty() => {
                        exit(1, &format!("error: cannot delete branch '{name}' used by worktree at '{}'", b.worktree))
                    }
                    Some(b) if b.merged => self.remove(name),
                    Some(_) => exit(1, &format!("error: the branch '{name}' is not fully merged")),
                    None => exit(1, &format!("error: branch '{name}' not found")),
                }
            }
            ["merge-base", "--is-ancestor", full, "HEAD"] => {
                match full.strip_prefix("refs/heads/").and_then(|n| self.find(n)) {
                    Some(b) if b.merged => exit(0, ""),
                    Some(_) => exit(1, ""),
                    None => exit(128, "fatal: Not a valid object name"),
                }
            }
            ["branch", "-D", name] => match self.find(name) {
                Some(b) if !b.worktree.is_empty() => {
                    exit(1, &format!("error: cannot delete branch '{name}' used by worktree at '{}'", b.worktree))
                }
                _ => self.remove(name),
            },
            ["worktree", "list", "--porcelain"] => {
                if self.worktree_list_fails {
                    return exit(129, "error: unknown option `porcelain'");
                }
                let mut sorted: Vec<&FakeBranch> = self.branches.iter().filter(|b| !b.worktree.is_empty()).collect();
                sorted.sort_by_key(|b| !b.head);
                ok(sorted
                    .iter()
                    .map(|b| {
                        let prunable = if b.stale_worktree {
                            "prunable gitdir file points to non-existent location\n"
                        } else {
                            ""
                        };
                        format!("worktree {}\nHEAD {}\nbranch refs/heads/{}\n{prunable}\n", b.worktree, b.sha, b.name)
                    })
                    .collect())
            }
            ["worktree", "prune"] => {
                if self.prune_cancelled {
                    return Err(Error::Cancelled);
                }
                if let Some(stderr) = &self.prune_error {
                    return exit(128, stderr);
                }
                for b in self.branches.iter_mut().filter(|b| b.stale_worktree) {
                    b.worktree.clear();
                    b.stale_worktree = false;
                }
                ok(String::new())
            }
            ["merge-base", "HEAD", full] => match full.strip_prefix("refs/heads/").and_then(|n| self.find(n)) {
                Some(_) => ok(format!("{MERGE_BASE}\n")),
                None => exit(128, "fatal: Not a valid object name"),
            },
            ["diff", MERGE_BASE, full] => {
                let name = full.strip_prefix("refs/heads/").unwrap();
                if self.diff_error.as_deref() == Some(name) {
                    return exit(128, "fatal: bad object");
                }
                match self.find(name) {
                    Some(b) if b.empty_diff => ok(String::new()),
                    Some(_) => ok(format!("diff --git a/{name} b/{name}\n+change\n")),
                    None => exit(128, "fatal: bad revision"),
                }
            }
            ["diff", "--name-only", "-z", "--no-renames", "--ignore-submodules=none", MERGE_BASE, full] => {
                ok(format!("{}\0", full.strip_prefix("refs/heads/").unwrap()))
            }
            ["log", "-p", "--full-diff", "--format=commit%x20%H", range, "--", paths @ ..]
                if *range == format!("{MERGE_BASE}..HEAD") =>
            {
                // Path-limited: the commits touching those paths (a branch changes the file
                // named like it), whole.
                let touches = |b: &FakeBranch| paths.contains(&format!(":(literal){}", b.name).as_str());
                let mut text = String::new();
                for b in self.branches.iter().filter(|b| b.squashed && touches(b)) {
                    text.push_str(&format!(
                        "commit {}\n\ndiff --git a/{} b/{}\n+change\n",
                        fake_sha("squash"),
                        b.name,
                        b.name
                    ));
                }
                ok(text)
            }
            ["patch-id", "--verbatim"] => {
                // One id per diff; the commit is the preceding `commit` line, zeros without one.
                let mut commit = "0".repeat(40);
                let mut out = String::new();
                for line in stdin.expect("patch-id reads stdin").lines() {
                    if let Some(sha) = line.strip_prefix("commit ") {
                        commit = sha.to_owned();
                    } else if let Some(rest) = line.strip_prefix("diff --git a/") {
                        let name = rest.split(' ').next().unwrap();
                        out.push_str(&format!("{} {commit}\n", patch_id(name)));
                    }
                }
                ok(out)
            }
            ["branch", name, sha] => {
                if self.restore_cancelled.as_deref() == Some(*name) {
                    return Err(Error::Cancelled);
                }
                if self.find(name).is_some() {
                    return exit(128, &format!("fatal: a branch named '{name}' already exists"));
                }
                self.branches.push(FakeBranch { sha: (*sha).to_owned(), ..branch(name) });
                ok(String::new())
            }
            other => panic!("unexpected git call: {other:?}"),
        }
    }
}

/// A mock IDE whose project `/repo` is one git repository answered by `git`.
pub fn install(git: FakeGit) -> (MockHost, Rc<RefCell<FakeGit>>) {
    let host = MockHost::install().with_capabilities(&["project.read", "vcs.read", "process:git", "storage"]);
    host.set_project_root(Some(ROOT));
    host.set_vcs_repositories(vec![RepositoryInfo { root: ROOT.into(), ..Default::default() }]);
    let git = Rc::new(RefCell::new(git));
    let handler = git.clone();
    host.on_process("git", move |args, stdin| handler.borrow_mut().run(args, stdin));
    (host, git)
}

/// The usual repository: current `main`, plus every kind of branch.
pub fn sample() -> FakeGit {
    FakeGit {
        branches: vec![
            branch("main").head().upstream("refs/remotes/origin/main", ""),
            branch("zeta"),
            branch("alpha").unmerged(),
            branch("gone").upstream("refs/remotes/origin/gone", "[gone]"),
            branch("tracked").upstream("refs/remotes/origin/tracked", "[ahead 1]"),
            branch("in-worktree").worktree("/repo-wt"),
        ],
        ..FakeGit::default()
    }
}

/// `(name, checked)` of the rendered checkboxes, or the message when there are none.
pub fn rows(plugin: &mut BranchCleaner, host: &MockHost) -> Result<Vec<(String, bool)>, String> {
    let view: View = plugin.render(git_branch_cleaner::VIEW, None, &host.invocation()).unwrap();
    match view.body {
        Body::Form(fields) => Ok(fields
            .into_iter()
            .filter_map(|f| match f.value {
                FieldValue::Checkbox(checked) => Some((f.label, checked)),
                _ => None,
            })
            .collect()),
        Body::Message(text) => Err(text),
        other => panic!("unexpected body {other:?}"),
    }
}

/// The read-only squash-merge check of one branch, after `for-each-ref --no-merged`.
pub fn squash_check(name: &str) -> Vec<Vec<String>> {
    let full = format!("refs/heads/{name}");
    vec![
        strings(&["merge-base", "HEAD", &full]),
        strings(&[&["diff"][..], &PLAIN_DIFF, &[MERGE_BASE, &full]].concat()),
        strings(&["patch-id", "--verbatim"]),
    ]
}

/// Lists the patch ids of HEAD's commits since the merge base that touch `name`'s paths.
pub fn head_patch_ids(name: &str) -> Vec<Vec<String>> {
    let full = format!("refs/heads/{name}");
    let range = format!("{MERGE_BASE}..HEAD");
    let path = format!(":(literal){name}");
    vec![
        strings(&["diff", "--name-only", "-z", "--no-renames", "--ignore-submodules=none", MERGE_BASE, &full]),
        strings(
            &[&["log", "-p"][..], &PLAIN_DIFF, &["--full-diff", "--format=commit%x20%H", &range, "--", &path]].concat(),
        ),
        strings(&["patch-id", "--verbatim"]),
    ]
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// `git` arguments after `-C /repo`, in call order.
pub fn git_calls(host: &MockHost) -> Vec<Vec<String>> {
    host.process_runs().into_iter().map(|r| r.args[2..].to_vec()).collect()
}

pub fn row(name: &str, checked: bool) -> (String, bool) {
    (name.to_owned(), checked)
}
