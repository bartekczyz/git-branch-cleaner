# Plan: `git-branch-cleaner` — OpenIDEA port of gitcleaner

Created 2026-12-10. Self-contained: executors need nothing else (the research notes in `docs/research/` are background only; everything required is copied here). Every code block below was compiled, formatted (`cargo fmt`), linted (`cargo clippy --all-targets -- -D warnings`) and tested (`cargo test`) against the pinned SDK in a scratch copy, stage by stage, before this plan was written. Copy code verbatim unless a step says otherwise.

## Context

### Goal
Port the IntelliJ plugin **gitcleaner** (github.com/polivkadev/gitcleaner, Apache-2.0, by Pavel Polivka) to **OpenIDEA** as a Rust → WebAssembly code plugin. Same feature set, OpenIDEA idioms, the original's bugs fixed, no new features.

Original feature set (what the port must do):
- One action, **"Delete Old Branches..."**, in the Git menus.
- Lists **local branches without a tracked branch**: no upstream configured, or the upstream is "gone" (configured but the remote-tracking ref no longer exists). Never the current branch. Remote branches and branches with a live upstream are never listed.
- One checkbox per branch. A branch is **pre-checked if fully merged into HEAD**, unchecked otherwise. Header text: `Local branches without tracked branch (unchecked ones are not fully merged to HEAD):`.
- A single toggle button reading `Select all` / `Select none` (`Select none` exactly when every row is checked).
- `Delete selected` deletes the checked branches sequentially in background work: safe `git branch -d`; when git refuses because the branch is not fully merged, the user is asked, and only then `git branch -D`. Errors per branch are reported and the rest continue.
- Notifications: errors (`Cannot Find Git`, `Cannot List Branches`), the result of the deletion with a **Restore** action that re-creates the deleted branches at their old commits.
- Repository choice: the only repository; else the repository of the file the action was run on; else the repository containing the project root; else error `Can't find git repository`.

Original bugs that must NOT be copied (each is fixed by the code below):
| Original bug | Port |
|---|---|
| No repository → error dialog **and** an uncaught `RuntimeException` | Error notification, command returns cleanly |
| `git branch --no-merged` parsed with `trim()`; worktree branches (`+ ` prefix) mis-parsed and wrongly pre-checked | Machine-readable `git for-each-ref` output; branches checked out in **any** worktree are never listed |
| `--no-merged` failure → every branch pre-checked (fails open) | Fails closed: the list is not shown, an error is notified |
| List not sorted | Sorted (byte order, as git sorts refnames) |
| Rows toggle only by mouse; clicking below the last row toggles it | Native IDE checkboxes (keyboard works, no hit-test quirk) |
| Empty list: button reads `Select none`, OK enabled | Empty list: message `No local branches without a tracked branch.`, toggle and delete disabled |
| Cancel button shown but never honoured | Loading and deleting check cancellation between git calls / branches |
| Error dialog shown from a background thread | All UI goes through host notifications |

Out of scope (YAGNI, binding): remote branch deletion, `git fetch --prune`, age/stale detection, protected-branch settings, settings pages, keyboard shortcuts, multi-repo batch, listing unmerged commits in the force-delete prompt.

### UI approach (decided)
A **declarative tool window** (`[[contributes.views]]`, no `web`) rendered by Rust: `Body::Form` with one `FieldValue::Checkbox` per branch, a read-only header label, and toolbar buttons `Refresh` (icon), `Select all`/`Select none` (text), `Delete selected` (text). The command loads the list and reveals the view. Why: it is the only verified API that supports pre-checked checkboxes plus select-all/none without writing a web page; `host::pick_many` cannot pre-select items (`PickItem` has only `key`, `label`, `description`), and a web dialog needs HTML/JS plus a message protocol. Force-delete confirmation uses `host::confirm`, which is allowed in view events (verified in the host source of v0.1.59: `runtime.rs` `view_event` sets `interactive = true` for every view event).

### Architecture
```
plugin.toml ── command "delete-old-branches" (Git branches popup, Tools menu, Find Action)
            ── command "restore-branches" (hidden; run by the notification's Restore button)
            ── view "branches" (tool window "Branch Cleaner")

src/lib.rs   HOST GLUE   BranchCleaner { session: Option<Session> }
               Plugin::run_command ─ open() ─ resolve() ─ load() ──► view revealed + refreshed
               Views::render ─────── ui::render(session)
               Views::handle ─────── Field(row) / toggle-all / refresh / delete ─ delete_selected()
               restore() (Restore button)
src/git.rs   HOST GLUE   Git { project, root }.run(args) = host::run_command(git -C <root> args)
               load(): version check → branch listing → not-merged listing → rows
               delete_branch(): rev-parse → branch -d → [merge-base --is-ancestor → confirm → branch -D]
src/refs.rs  PURE        git output parsing, version check, argument validation
src/model.rs PURE        rows, selection, toggle label, status line, repository selection
src/report.rs PURE       batch runner (cancellation), outcome summary texts, Restore payload (JSON)
src/ui.rs    PURE        View data for the tool window
src/messages.rs PURE     every user-facing string
```
Pure modules make no host calls and are unit-tested with plain `cargo test`. Host glue is tested natively against the SDK's `MockHost` with a scripted fake git (`tests/common/mod.rs`). `tests/real_git.rs` checks the git formats against the real git binary.

### File map (final state)
| Path | Task | Purpose |
|---|---|---|
| `Cargo.toml`, `Cargo.lock`, `rustfmt.toml` | 1 | crate (cdylib + rlib), pinned SDK, formatting |
| `plugin.toml` | 1 | manifest (final from Task 1 on) |
| `.gitignore` | 1 | adds `/target`, `/dist`, `*.oiplugin` |
| `src/lib.rs` | 1, 5, 6, 7 | plugin + views host glue |
| `src/messages.rs` | 1 | strings |
| `src/refs.rs` | 2 | git parsing (pure) |
| `tests/real_git.rs` | 2 | contract test against real git |
| `src/model.rs`, `src/ui.rs` | 3 | selection model, repository choice, view data (pure) |
| `src/report.rs` | 4 | batch runner, summaries, restore payload (pure) |
| `src/git.rs` | 5, 6 | git runner, load, delete (host glue) |
| `tests/common/mod.rs`, `tests/listing.rs` | 5 | MockHost harness, listing flow tests |
| `tests/deleting.rs` | 6 | delete flow tests |
| `tests/restoring.rs` | 7 | restore flow tests |
| `README.md`, `LICENSE` | 8 | docs, attribution, license |

### Verified OpenIDEA API facts (SDK `openidea-plugin` at tag `v0.1.59`, plugin API 1.22)
Read from the SDK source at that tag; do not use anything not listed here.
- Crate root re-exports: `Error, Invocation, NotificationAction, NotificationLevel, Plugin, ProcessOutput, Project, Task, RepositoryInfo, GitActionContext, GitActionBranch, PickItem, host, register_plugin`. Views: `openidea_plugin::views::{Body, Button, Field, FieldValue, View, ViewEvent, Viewport, Views}`. Mock: `openidea_plugin::mock::{MockHost, Notification}`.
- `pub trait Plugin: 'static { fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {Ok(())} fn deactivate(&mut self) {} fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error>; fn handle_events(&mut self, _events: &[Event], _ctx: &Invocation) {} }`. `Ok(Some(text))` is shown to the user; `Err(Error::Cancelled | Error::Denied(_))` are not counted as failures.
- `register_plugin!(BranchCleaner, views);` — type must be `Plugin + Views + Default`.
- `pub trait Views { fn render(&mut self, view: &str, viewport: Option<Viewport>, ctx: &Invocation) -> Result<View, Error>; fn handle(&mut self, _view: &str, _event: ViewEvent, _ctx: &Invocation) -> Result<(), Error> { Ok(()) } }`
- `View { toolbar: Vec<Button>, body: Body, status: Option<String> }`; `View::new(body)`, `View::message(text)`, `.button(Button)`, `.status(&str)`. `Button::new(id, label).icon(name).enabled(bool)`; a button **with** an icon renders icon-only (label = tooltip), without icon as a text button. `Body` (`#[non_exhaustive]`): `Message(String)`, `Form(Vec<Field>)`, …. `Field::new(key, label, FieldValue)`; `FieldValue::Checkbox(bool)` (label drawn beside the box), `FieldValue::label(text)` (read-only text, API 1.3). Field keys are clipped to 128 bytes, so rows use index keys `row:<i>`.
- `ViewEvent` (`#[non_exhaustive]`, needs a `_` arm): `Button(String)`, `Field(String /*key*/, String /*"true"|"false" for checkboxes*/)`, ….
- `host::refresh_view(view: &str)` (re-render), `host::reveal_view(view: &str) -> Result<(), Error>` (bring to front in the invoking window).
- `Invocation`: `project() -> Option<Project>`, `editor() -> Option<TextEditor>` (`TextEditor::path() -> String`, no capability), `selected_paths() -> Vec<String>`, `git_action_context() -> Option<GitActionContext>` (needs `vcs.read`; `GitActionContext { repositories: Vec<String>, branch: Option<GitActionBranch> }`; from `git.branches.popup` `branch` is `None`; from Find Action/Tools there is no context).
- `Project`: `root() -> Result<String, Error>` (`project.read`), `vcs_roots() -> Result<Vec<String>, Error>` (`vcs.read`; mapped Git worktree roots within or enclosing the project).
- `host::Command::new("git").arg(&str).args(iter)`; `host::run_command(&Command, Some(&project), None) -> Result<ProcessOutput, Error>` runs the approved `process:git` in the project root, never through a shell. `ProcessOutput { status: Option<i32> /* None = signal */, stdout: String, stderr: String }`. A non-zero git exit is `Ok` with that status; `Err` means a host error.
- `host::begin_task(title, cancellable) -> Task`; `task.report(done: u32, total: Option<u32>, message: Option<&str>)`; `task.is_cancelled() -> bool`; dropping it ends the task. Limits: a call may run 5 s, or 60 s while a task is open, renewed by each `report`/`is_cancelled`; time spent waiting in `confirm` does not count.
- `host::confirm(title, body) -> Result<bool, Error>` (OK → `true`; Cancel/Escape → `false`); allowed in commands and view events.
- `host::notify(level, title, body)`; `host::notify_with_actions(level, title, body, &[NotificationAction]) -> Result<(), Error>` (≤3 actions, argument ≤ 64 KiB, each action runs one of this plugin's declared commands with the argument). `NotificationAction::new(label, command_id).argument(text)`. `NotificationLevel::{Info, Warning, Error}`.
- `Error` variants and `Display`: `Denied(c)` → `permission denied: {c} is not granted`; `Stale`; `NotFound(m)` → `not found: {m}`; `Invalid(m)` → `invalid: {m}`; `Cancelled` → `cancelled`; `Failed(m)` → `{m}`. `impl From<&str> / From<String> for Error` (→ `Failed`).
- `MockHost` (native tests only): `MockHost::install()` (grants every value-less capability, project root `/project`), `.with_capabilities(&[..])` (exact set; `process:git` must be listed explicitly), `.with_git_action_context(GitActionContext)`, `set_project_root(Some(path))`, `set_vcs_repositories(Vec<RepositoryInfo>)` (`RepositoryInfo` derives `Default`; `vcs_roots` returns the roots that contain or are inside the project root), `on_process("git", |args: &[String], stdin: Option<&str>| -> Result<ProcessOutput, Error>)` (the handler must not call host functions), `process_runs() -> Vec<ProcessRun { program, args, env, cwd }>`, `answer_next_prompt(Some(&["ok"]))` (next `confirm` → `true`; unscripted → `false`), `notifications() -> Vec<Notification { level, title, body }>` (includes those sent with actions), `notifications_with_actions() -> Vec<ActionNotification { notification, actions }>`, `tasks() -> Vec<MockTask { title, reports: Vec<(u32, Option<u32>, Option<String>)>, cancelled, ended }>`, `revealed_views()`, `refreshed_views()`, `invocation()`.
- Menu ids accepted by `openidea-plugin check` (complete list): `editor.context, projectView.context, editorTab.context, tools, viewItem.context, commit.message, editor.title, mainToolbar, problems.context, searchResults.context, services.context, services.toolbar, openIn, database.*.context, runConsole.toolbar, customEditor.toolbar, git.branches.popup, git.branch.context`. There is **no** VCS/Git main-menu id; the best Git placement is `git.branches.popup` (the top Git branch popup). `git.branch.context` is per-branch-row and is not used.
- `openidea-plugin build [dir]` runs `cargo build --release --target wasm32-wasip2`, copies the crate's `<lib_name>.wasm` to `dist/plugin.wasm`, then runs `check`. `check` prints `code: dist/plugin.wasm (<size>, plugin API 1.22)`, contribution/capability lines and `ok` last. `pack [dir]` writes `<id>-<version>.oiplugin` (unsigned) into the current directory, including the files the manifest references plus `LICENSE`/`README.md`.

## Global Constraints

- Repo: `/Users/bartek/projects/openidea/git-branch-cleaner`, branch `feat/git-branch-cleaner`. Plugin sources live at the repo root (`plugin.toml` at root). Run every command from the repo root. Never edit `docs/research/*`. Do not `git add` `docs/` (see Unresolved Questions) — stage only the files a task lists.
- Toolchain: Rust stable (edition 2024), `cargo`, `rustup`, `openidea-plugin` CLI 0.1.59 in `~/.cargo/bin`. Native target `aarch64-apple-darwin` (tests); plugin target `wasm32-wasip2` (added in Task 1). Git ≥ 2.28 on the dev machine (the real-git test uses `git init -b`).
- Plugin id `bartek.git-branch-cleaner`; display name `Git Branch Cleaner`; version `0.1.0`; license `Apache-2.0`; category `vcs`.
- Cargo package `git-branch-cleaner` (lib `git_branch_cleaner`), `crate-type = ["cdylib", "rlib"]`, standalone `[workspace]`.
- SDK: `openidea-plugin = { git = "https://github.com/l0ng-ai/openidea", tag = "v0.1.59" }` (plugin API 1.22). Other deps: `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`. No other dependencies.
- `engines.openidea = "^1.22"` (component is built for 1.22; `git.branches.popup` needs 1.21, command `hidden` needs 1.22, `[capabilities.reasons]` needs 1.19).
- `wasm = "dist/plugin.wasm"`; `activation = ["on-view:branches"]` (commands activate implicitly).
- Capabilities: required `project.read`, `vcs.read`, `process:git`; no optional ones.
- Commands: `delete-old-branches` (title `Delete Old Branches...`, category `Git`); `restore-branches` (title `Restore Deleted Branches`, category `Git`, `hidden = true`).
- Menus: `git.branches.popup` → `delete-old-branches`; `tools` → `delete-old-branches`.
- View: id `branches`, title `Branch Cleaner`, icon `branch`, location `right`. Toolbar button ids: `refresh` (label `Refresh`, icon `refresh`), `toggle-all`, `delete`. Form field keys: `header`, `row:<index>`.
- Rust constants: `VIEW = "branches"`, `COMMAND_DELETE_OLD_BRANCHES = "delete-old-branches"`, `COMMAND_RESTORE_BRANCHES = "restore-branches"` (in `src/lib.rs`).
- Git invocations (exact argv; every call is `git -C <repo root> …`, run with the project as cwd):
  | Purpose | argv after `git -C <root>` | Interpretation |
  |---|---|---|
  | version check | `version` | status ≠ 0 or host error → "Cannot Find Git"; parse `git version X.Y…`; `(X,Y) < (2,23)` or unparseable → unsupported |
  | branch listing | `for-each-ref --format=%(refname)%09%(HEAD)%09%(upstream)%09%(upstream:track)%09%(worktreepath) refs/heads` | TAB-separated, `splitn(5)`; candidate ⇔ HEAD field ≠ `*` ∧ worktree empty ∧ (upstream empty ∨ track == `[gone]`) |
  | not merged into HEAD | `for-each-ref --no-merged=HEAD --format=%(refname) refs/heads` | one `refs/heads/<name>` per line; skipped when there are no candidates |
  | tip before delete | `rev-parse --verify --quiet refs/heads/<name>` | stdout = SHA for Restore; failure → "branch not found" |
  | safe delete | `branch -d <name>` | status 0 → deleted |
  | merged check after `-d` failed | `merge-base --is-ancestor refs/heads/<name> HEAD` | status 1 → not fully merged → confirm; anything else → report `-d`'s error |
  | force delete (after confirm) | `branch -D <name>` | status 0 → deleted (forced) |
  | restore | `branch <name> <sha>` | status 0 → restored |
  Minimum git 2.23 (`%(worktreepath)` shipped with the 2.23 `git branch` worktree marker). Failure text = trimmed stderr, else trimmed stdout, else `git exited with status N` / `git was terminated by a signal`.
- Message texts (all in `src/messages.rs`; tests assert them):
  | Constant | Text |
  |---|---|
  | `LOADING_TASK` | `Loading branch info...` |
  | `DELETING_TASK` | `Deleting branches...` |
  | `RESTORING_TASK` | `Restoring branches...` |
  | `GIT_MISSING_TITLE` | `Cannot Find Git` |
  | `GIT_MISSING_BODY` | `Cannot find git executable.` (+ `\n<detail>`) |
  | `GIT_UNSUPPORTED_BODY` | `Your version of git is not supported. Git 2.23 or newer is required.` |
  | `LIST_FAILED_TITLE` | `Cannot List Branches` |
  | `NO_REPOSITORY_BODY` | `Can't find git repository` |
  | `HEADER` | `Local branches without tracked branch (unchecked ones are not fully merged to HEAD):` |
  | `EMPTY_HINT` | `Run "Delete Old Branches..." from the Git branches popup or the Tools menu to list branches.` |
  | `NO_BRANCHES` | `No local branches without a tracked branch.` |
  | `SELECT_ALL` / `SELECT_NONE` | `Select all` / `Select none` |
  | `DELETE_SELECTED` / `REFRESH` | `Delete selected` / `Refresh` |
  | `FORCE_TITLE` | `Branch Not Fully Merged` |
  | `force_body(name)` | `Branch "<name>" is not fully merged into HEAD.\nDelete it anyway (git branch -D)?` |
  | `DELETED_TITLE` | `Delete Old Branches` |
  | `DELETE_FAILED_TITLE` | `Branch Deletion Failed` |
  | `RESTORE_ACTION` | `Restore` |
  | `RESTORED_TITLE` / `RESTORE_FAILED_TITLE` | `Branches Restored` / `Branch Restore Failed` |
  Summary bodies (built in `src/report.rs`): `Deleted N branch(es): a, b (forced)`, `Kept N branch(es) not fully merged: c`, `Cancelled; N branch(es) not processed.` (joined by `\n`); error body one `name: reason` line per failure; `Restored N branch(es): a, b`. At most 10 names/lines, then `, and K more` / `\nand K more`. Status line: `<checked> of <total> selected · <root>`.
- Restore payload (notification action argument): JSON `{"root":"<repo root>","branches":[["<name>","<sha>"],…]}`; omitted (plain notification) if > 65536 bytes. Decoding rejects empty root, no branches, names that are empty/start with `-`/contain whitespace or control chars, and object ids that are not 40 or 64 hex chars.
- Every task ends green on: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`. Tasks 1 and 8 also run `openidea-plugin build`.
- One commit per task, conventional-commit message given in the task (add any trailer your environment requires). Progress through tasks automatically.

## Task 1: Toolchain and plugin scaffold

**Status:** Pending ⌛️

**Description.** Add the `wasm32-wasip2` Rust target, then create the crate and the final manifest. `src/lib.rs` is a stub: both commands return `Err("not implemented yet")`, the view renders the empty-state hint. All user-facing strings go in `src/messages.rs` now. The goal is a component that builds, passes `openidea-plugin check`, and has native tests running against `MockHost`.

**Files.**
- Create: `Cargo.toml`, `rustfmt.toml`, `plugin.toml`, `src/lib.rs`, `src/messages.rs`, `Cargo.lock` (generated).
- Modify: `.gitignore`.

**Steps.**
1. Add the target: `rustup target add wasm32-wasip2`; confirm `rustup target list --installed` shows `wasm32-wasip2`.
2. Write `.gitignore` (keep the existing first line):
```gitignore
.superpowers/
/target
/dist
*.oiplugin
```
3. Write `Cargo.toml`:
```toml
[package]
name = "git-branch-cleaner"
version = "0.1.0"
edition = "2024"
publish = false

# A plugin builds on its own (target wasm32-wasip2), outside any IDE workspace.
[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
openidea-plugin = { git = "https://github.com/l0ng-ai/openidea", tag = "v0.1.59" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[profile.release]
opt-level = "s"
lto = true
strip = true
codegen-units = 1
panic = "abort"
```
4. Write `rustfmt.toml` (same settings as the OpenIDEA repository):
```toml
max_width = 120
use_small_heuristics = "Max"
```
5. Write `plugin.toml` (final; later tasks do not change it):
```toml
id = "bartek.git-branch-cleaner"
name = "Git Branch Cleaner"
version = "0.1.0"
description = "Deletes local Git branches that have no upstream or whose upstream is gone. Branches already merged into HEAD are pre-selected; unmerged ones are force-deleted only after confirmation."
license = "Apache-2.0"
categories = ["vcs"]
engines.openidea = "^1.22"
wasm = "dist/plugin.wasm"
activation = ["on-view:branches"]

[capabilities]
required = ["project.read", "vcs.read", "process:git"]

[capabilities.reasons]
"project.read" = "Finds the project's root folder to pick the repository."
"vcs.read" = "Lists the project's Git repositories and the repository chosen in the Git menu."
"process:git" = "Lists local branches, checks which are merged into HEAD, deletes the ones you select and restores them on request."

[[contributes.commands]]
id = "delete-old-branches"
title = "Delete Old Branches..."
category = "Git"

[[contributes.commands]]
id = "restore-branches"
title = "Restore Deleted Branches"
category = "Git"
hidden = true

[[contributes.menus]]
menu = "git.branches.popup"
command = "delete-old-branches"

[[contributes.menus]]
menu = "tools"
command = "delete-old-branches"

[[contributes.views]]
id = "branches"
title = "Branch Cleaner"
icon = "branch"
location = "right"
```
6. Write `src/messages.rs`:
```rust
//! Every user-facing text, in one place.

pub const LOADING_TASK: &str = "Loading branch info...";
pub const DELETING_TASK: &str = "Deleting branches...";
pub const RESTORING_TASK: &str = "Restoring branches...";

pub const GIT_MISSING_TITLE: &str = "Cannot Find Git";
pub const GIT_MISSING_BODY: &str = "Cannot find git executable.";
pub const GIT_UNSUPPORTED_BODY: &str = "Your version of git is not supported. Git 2.23 or newer is required.";
pub const LIST_FAILED_TITLE: &str = "Cannot List Branches";
pub const NO_REPOSITORY_BODY: &str = "Can't find git repository";

pub const HEADER: &str = "Local branches without tracked branch (unchecked ones are not fully merged to HEAD):";
pub const EMPTY_HINT: &str =
    "Run \"Delete Old Branches...\" from the Git branches popup or the Tools menu to list branches.";
pub const NO_BRANCHES: &str = "No local branches without a tracked branch.";
pub const SELECT_ALL: &str = "Select all";
pub const SELECT_NONE: &str = "Select none";
pub const DELETE_SELECTED: &str = "Delete selected";
pub const REFRESH: &str = "Refresh";

pub const FORCE_TITLE: &str = "Branch Not Fully Merged";
pub const DELETED_TITLE: &str = "Delete Old Branches";
pub const DELETE_FAILED_TITLE: &str = "Branch Deletion Failed";
pub const RESTORE_ACTION: &str = "Restore";
pub const RESTORED_TITLE: &str = "Branches Restored";
pub const RESTORE_FAILED_TITLE: &str = "Branch Restore Failed";

/// Body of the force-delete confirmation for `name`.
pub fn force_body(name: &str) -> String {
    format!("Branch \"{name}\" is not fully merged into HEAD.\nDelete it anyway (git branch -D)?")
}
```
7. TDD: write `src/lib.rs` with the test module first (it is part of the file below), run `cargo test` once with the `Views` impl temporarily returning `Ok(View::message(""))` to see `the_view_starts_with_a_hint` fail, then use the final stub:
```rust
//! Git Branch Cleaner: deletes local branches whose upstream is missing or gone.
//! Host glue lives here and in `git`; `refs`, `model`, `report` and `ui` are pure.

pub mod messages;

use crate::messages::EMPTY_HINT;
use openidea_plugin::views::{View, Viewport, Views};
use openidea_plugin::{Error, Invocation, Plugin, register_plugin};

pub const VIEW: &str = "branches";
pub const COMMAND_DELETE_OLD_BRANCHES: &str = "delete-old-branches";
pub const COMMAND_RESTORE_BRANCHES: &str = "restore-branches";

#[derive(Default)]
pub struct BranchCleaner {}

impl Plugin for BranchCleaner {
    fn run_command(&mut self, id: &str, _ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            COMMAND_DELETE_OLD_BRANCHES | COMMAND_RESTORE_BRANCHES => Err("not implemented yet".into()),
            _ => Err(format!("unknown command {id}").into()),
        }
    }
}

impl Views for BranchCleaner {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::message(EMPTY_HINT))
    }
}

register_plugin!(BranchCleaner, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    use openidea_plugin::views::Body;

    #[test]
    fn the_view_starts_with_a_hint() {
        let host = MockHost::install();
        let view = BranchCleaner::default().render(VIEW, None, &host.invocation()).unwrap();
        assert_eq!(view.body, Body::Message(EMPTY_HINT.into()));
    }

    #[test]
    fn unknown_views_and_commands_fail() {
        let host = MockHost::install();
        let mut plugin = BranchCleaner::default();
        assert_eq!(plugin.render("other", None, &host.invocation()).unwrap_err(), Error::NotFound("other".into()));
        assert!(plugin.run_command("nope", &host.invocation(), None).is_err());
    }
}
```
8. Verify: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `openidea-plugin build`.
9. Commit `.gitignore Cargo.toml Cargo.lock rustfmt.toml plugin.toml src/lib.rs src/messages.rs`.

**Success criteria.**
- `rustup target list --installed` includes `wasm32-wasip2`.
- `cargo test` → lib unit tests `2 passed`.
- `cargo clippy --all-targets -- -D warnings` → no warnings; `cargo fmt --check` → no diff.
- `openidea-plugin build` → exits 0, creates `dist/plugin.wasm`; output contains `bartek.git-branch-cleaner 0.1.0 — Git Branch Cleaner` and `  code: dist/plugin.wasm (…, plugin API 1.22)`; last line `ok`.
- `git status --short` shows no `target/`, `dist/` entries.

**Commit message.** `chore: scaffold git-branch-cleaner OpenIDEA plugin`

## Task 2: Parse git branch listings (pure)

**Status:** Pending ⌛️

**Description.** Pure module `src/refs.rs`: parses `git version`, the TAB-separated `for-each-ref` branch listing and the not-merged listing; classifies candidates (no upstream or `[gone]`, not HEAD, not checked out in any worktree); sorts names; formats git failures; validates branch names and object ids. Plus `tests/real_git.rs`, a contract test that builds a throw-away repository with the real git (isolated from user config via `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`) and checks that the formats, the parser and the exit statuses the delete flow relies on match reality. It skips itself when git is missing.

Parsing rules: ignore empty lines; `str::lines` (handles `\r\n`); each branch line must have exactly 5 TAB-separated fields via `splitn(5, '\t')` (the worktree path, last, may contain TABs); refname must start with `refs/heads/` and have a non-empty rest; any other line is an error (fail closed). HEAD field `*` means current branch.

**Files.**
- Create: `src/refs.rs`, `tests/real_git.rs`.
- Modify: `src/lib.rs` (add `pub mod refs;` after `pub mod messages;`).

**Steps.**
1. TDD: create `src/refs.rs` with the `#[cfg(test)] mod tests` block below and the public items with `todo!()` bodies; add `pub mod refs;` to `src/lib.rs`; `cargo test refs::` → tests fail (panics at `todo!()`).
2. Fill in the implementations so the file is exactly:
```rust
//! Parsing git's machine-readable output, and checks on values passed to git.
//! Pure: no host calls.

use openidea_plugin::ProcessOutput;
use std::collections::BTreeSet;

/// Oldest git with every command and format atom used here (`%(worktreepath)`).
pub const MIN_GIT: (u32, u32) = (2, 23);

/// `git for-each-ref` format of the branch listing: full refname, HEAD marker (`*` or
/// space), upstream refname, upstream track (`[gone]`, `[ahead 1]`, …) and the path of
/// the worktree that has the branch checked out. TAB-separated: refnames cannot contain
/// TAB, and the path, which can, comes last.
pub const BRANCH_FORMAT: &str = "--format=%(refname)%09%(HEAD)%09%(upstream)%09%(upstream:track)%09%(worktreepath)";

/// `git for-each-ref` format of the not-merged listing: one full refname per line.
pub const REFNAME_FORMAT: &str = "--format=%(refname)";

const HEADS: &str = "refs/heads/";

/// `(major, minor)` from `git version` output such as
/// `git version 2.39.3 (Apple Git-145)` or `git version 2.45.1.windows.1`.
pub fn parse_git_version(stdout: &str) -> Option<(u32, u32)> {
    let rest = stdout.trim().strip_prefix("git version ")?;
    let mut numbers = rest.split(|c: char| !c.is_ascii_digit());
    let major = numbers.next()?.parse().ok()?;
    let minor = numbers.next()?.parse().ok()?;
    Some((major, minor))
}

/// Whether this plugin can work with that git version.
pub fn is_supported(version: (u32, u32)) -> bool {
    version >= MIN_GIT
}

/// One line of the [`BRANCH_FORMAT`] listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBranch {
    /// Short name, e.g. `feature/x`.
    pub name: String,
    /// Checked out in the current worktree.
    pub is_head: bool,
    /// Configured upstream refname; empty when none.
    pub upstream: String,
    /// `%(upstream:track)`: `[gone]` when the upstream ref no longer exists.
    pub track: String,
    /// Worktree that has the branch checked out; empty when none.
    pub worktree: String,
}

impl LocalBranch {
    /// Offered for deletion: no upstream or a gone one, and not checked out anywhere.
    pub fn is_candidate(&self) -> bool {
        !self.is_head && self.worktree.is_empty() && (self.upstream.is_empty() || self.track == "[gone]")
    }
}

/// Parses the [`BRANCH_FORMAT`] listing. Any unexpected line is an error (fail closed).
pub fn parse_branches(stdout: &str) -> Result<Vec<LocalBranch>, String> {
    stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.splitn(5, '\t').collect();
            let &[refname, head, upstream, track, worktree] = fields.as_slice() else {
                return Err(format!("unexpected git output: {line}"));
            };
            Ok(LocalBranch {
                name: short_name(refname)?,
                is_head: head == "*",
                upstream: upstream.to_owned(),
                track: track.to_owned(),
                worktree: worktree.to_owned(),
            })
        })
        .collect()
}

/// Names of the candidates, sorted (byte order, as git sorts refnames).
pub fn candidate_names(branches: &[LocalBranch]) -> Vec<String> {
    let mut names: Vec<String> = branches.iter().filter(|b| b.is_candidate()).map(|b| b.name.clone()).collect();
    names.sort();
    names
}

/// Parses a [`REFNAME_FORMAT`] listing into short branch names.
pub fn parse_ref_names(stdout: &str) -> Result<BTreeSet<String>, String> {
    stdout.lines().filter(|line| !line.is_empty()).map(short_name).collect()
}

fn short_name(refname: &str) -> Result<String, String> {
    match refname.strip_prefix(HEADS) {
        Some(name) if !name.is_empty() => Ok(name.to_owned()),
        _ => Err(format!("unexpected ref: {refname}")),
    }
}

/// The process exited with status 0.
pub fn succeeded(out: &ProcessOutput) -> bool {
    out.status == Some(0)
}

/// What to tell the user about a failed git run: its stderr, else its stdout, else the status.
pub fn failure_message(out: &ProcessOutput) -> String {
    let text = if out.stderr.trim().is_empty() { out.stdout.trim() } else { out.stderr.trim() };
    match (text.is_empty(), out.status) {
        (false, _) => text.to_owned(),
        (true, Some(code)) => format!("git exited with status {code}"),
        (true, None) => "git was terminated by a signal".to_owned(),
    }
}

/// A branch name that is safe to pass to git as an argument.
pub fn is_safe_branch_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// A full SHA-1 (40) or SHA-256 (64) object id in hex.
pub fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(status: Option<i32>, stdout: &str, stderr: &str) -> ProcessOutput {
        ProcessOutput { status, stdout: stdout.into(), stderr: stderr.into() }
    }

    #[test]
    fn parses_git_versions() {
        assert_eq!(parse_git_version("git version 2.39.3 (Apple Git-145)\n"), Some((2, 39)));
        assert_eq!(parse_git_version("git version 2.45.1.windows.1"), Some((2, 45)));
        assert_eq!(parse_git_version("git version 2.23.0"), Some((2, 23)));
        assert_eq!(parse_git_version("git version 3"), None);
        assert_eq!(parse_git_version("hg version 2.30"), None);
        assert_eq!(parse_git_version(""), None);
    }

    #[test]
    fn supports_git_2_23_and_newer() {
        assert!(!is_supported((2, 22)));
        assert!(!is_supported((1, 99)));
        assert!(is_supported((2, 23)));
        assert!(is_supported((2, 54)));
        assert!(is_supported((3, 0)));
    }

    #[test]
    fn parses_the_branch_listing() {
        let stdout = "refs/heads/main\t*\trefs/remotes/origin/main\t\t\n\
                      refs/heads/feature/x\t \t\t\t\n\
                      refs/heads/old\t \trefs/remotes/origin/old\t[gone]\t\n\
                      refs/heads/wt\t \t\t\t/tmp/my\tworktree\n";
        let branches = parse_branches(stdout).unwrap();
        assert_eq!(branches.len(), 4);
        assert_eq!(
            branches[0],
            LocalBranch {
                name: "main".into(),
                is_head: true,
                upstream: "refs/remotes/origin/main".into(),
                track: String::new(),
                worktree: String::new(),
            }
        );
        assert_eq!(branches[1].name, "feature/x");
        assert!(!branches[1].is_head);
        assert_eq!(branches[2].track, "[gone]");
        assert_eq!(branches[3].worktree, "/tmp/my\tworktree");
    }

    #[test]
    fn parses_crlf_and_empty_output() {
        assert_eq!(parse_branches("").unwrap(), vec![]);
        let branches = parse_branches("refs/heads/a\t \t\t\t\r\n").unwrap();
        assert_eq!(branches[0].name, "a");
        assert_eq!(branches[0].worktree, "");
    }

    #[test]
    fn rejects_unexpected_branch_lines() {
        assert!(parse_branches("refs/heads/a\t \t\n").is_err());
        assert!(parse_branches("refs/tags/v1\t \t\t\t\n").is_err());
        assert!(parse_branches("refs/heads/\t \t\t\t\n").is_err());
    }

    fn branch(name: &str, head: bool, upstream: &str, track: &str, worktree: &str) -> LocalBranch {
        LocalBranch {
            name: name.into(),
            is_head: head,
            upstream: upstream.into(),
            track: track.into(),
            worktree: worktree.into(),
        }
    }

    #[test]
    fn classifies_candidates() {
        assert!(branch("local", false, "", "", "").is_candidate(), "no upstream");
        assert!(branch("gone", false, "refs/remotes/origin/gone", "[gone]", "").is_candidate(), "upstream gone");
        assert!(!branch("live", false, "refs/remotes/origin/live", "", "").is_candidate(), "live upstream");
        assert!(!branch("ahead", false, "refs/remotes/origin/ahead", "[ahead 2]", "").is_candidate());
        assert!(!branch("current", true, "", "", "/repo").is_candidate(), "current branch");
        assert!(!branch("current", true, "", "", "").is_candidate(), "HEAD marker alone excludes");
        assert!(!branch("other-wt", false, "", "", "/repo-wt").is_candidate(), "checked out in another worktree");
        assert!(!branch("gone-wt", false, "refs/remotes/o/g", "[gone]", "/wt").is_candidate());
    }

    #[test]
    fn candidate_names_are_sorted() {
        let branches = vec![
            branch("zeta", false, "", "", ""),
            branch("main", true, "", "", "/repo"),
            branch("Alpha", false, "", "", ""),
            branch("alpha", false, "", "", ""),
            branch("tracked", false, "refs/remotes/origin/tracked", "", ""),
        ];
        assert_eq!(candidate_names(&branches), vec!["Alpha", "alpha", "zeta"]);
    }

    #[test]
    fn parses_ref_names() {
        let names = parse_ref_names("refs/heads/b\nrefs/heads/a/x\n\n").unwrap();
        assert_eq!(names.into_iter().collect::<Vec<_>>(), vec!["a/x", "b"]);
        assert!(parse_ref_names("").unwrap().is_empty());
        assert!(parse_ref_names("  a\n").is_err(), "not machine-readable output");
    }

    #[test]
    fn reports_failures() {
        assert!(succeeded(&out(Some(0), "", "")));
        assert!(!succeeded(&out(Some(1), "", "")));
        assert!(!succeeded(&out(None, "", "")));
        assert_eq!(failure_message(&out(Some(1), "x", "  error: boom\n")), "error: boom");
        assert_eq!(failure_message(&out(Some(1), "fatal: out\n", " \n")), "fatal: out");
        assert_eq!(failure_message(&out(Some(128), "", "")), "git exited with status 128");
        assert_eq!(failure_message(&out(None, "", "")), "git was terminated by a signal");
    }

    #[test]
    fn validates_branch_names() {
        assert!(is_safe_branch_name("feature/x-1"));
        assert!(is_safe_branch_name("ünïcode"));
        assert!(!is_safe_branch_name(""));
        assert!(!is_safe_branch_name("-D"));
        assert!(!is_safe_branch_name("--upload-pack=evil"));
        assert!(!is_safe_branch_name("a b"));
        assert!(!is_safe_branch_name("a\nb"));
    }

    #[test]
    fn validates_object_ids() {
        assert!(is_object_id(&"a".repeat(40)));
        assert!(is_object_id(&"0123456789abcdef".repeat(4)));
        assert!(is_object_id(&"ABCDEF0123".repeat(4)));
        assert!(!is_object_id(&"a".repeat(39)));
        assert!(!is_object_id(&"g".repeat(40)));
        assert!(!is_object_id("HEAD"));
    }
}
```
3. Create `tests/real_git.rs`:
```rust
//! Checks the git formats and parsing against the real git on this machine, in a
//! throw-away repository. Skipped when git is not installed.

use git_branch_cleaner::refs::{BRANCH_FORMAT, REFNAME_FORMAT, candidate_names, parse_branches, parse_ref_names};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Runs git in `dir`, isolated from the user's and the system's git config.
fn git(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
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
```
4. Verify (`cargo test`, clippy, fmt) and commit `src/refs.rs src/lib.rs tests/real_git.rs`.

**Success criteria.**
- `cargo test` → lib unit tests `13 passed`; `tests/real_git.rs` `1 passed` (not printing "skipped").
- clippy and fmt clean.

**Commit message.** `feat: parse git branch listings for cleanup candidates`

## Task 3: Selection model, repository choice and view data (pure)

**Status:** Pending ⌛️

**Description.** `src/model.rs`: `BranchRow { name, merged, checked }`, `Session { root, rows }`, `build_rows` (sort, dedup, merged ⇒ checked), `all_checked` (false for empty), `toggle_all_label` (`Select none` iff all checked), `toggle_all` (check all, or uncheck all when all are checked), `set_checked`, `checked_names`, `checked_count`, `status_text`, `row_key`/`parse_row_key`, and repository selection: `repo_containing` (deepest root equal to or containing the path, `/` or `\` separators, trailing separators ignored) and `select_repository(roots, context_path, project_root)` — 0 roots → none; 1 → it; else the root containing the context path; else the root containing the project root; else none (original precedence). `src/ui.rs`: `render(Option<&Session>) -> View` — hint + Refresh when nothing is loaded; message `NO_BRANCHES` with disabled toggle/delete for an empty list; otherwise a Form: header label field (key `header`, empty label, value `HEADER`) and one checkbox per row (key `row:<i>`, label = branch name); toolbar `[Refresh(icon refresh), toggle-all(label rule, enabled iff rows), delete("Delete selected", enabled iff any checked)]`; status `status_text`.

**Files.**
- Create: `src/model.rs`, `src/ui.rs`.
- Modify: `src/lib.rs` — the module list becomes `pub mod messages; pub mod model; pub mod refs; pub mod ui;` (one per line, alphabetical). Nothing else changes in `lib.rs` yet.

**Steps.**
1. TDD: create both files with their test modules and `todo!()` bodies, add the modules, `cargo test model:: ui::` → failing.
2. Final `src/model.rs`:
```rust
//! The branch list shown in the view, its selection, and which repository to use.
//! Pure: no host calls.

use crate::messages::{SELECT_ALL, SELECT_NONE};
use std::collections::BTreeSet;

/// One branch offered for deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    /// Fully merged into HEAD (not listed by `--no-merged=HEAD`).
    pub merged: bool,
    pub checked: bool,
}

/// A loaded branch list of one repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub root: String,
    pub rows: Vec<BranchRow>,
}

/// Rows for `names`, sorted and de-duplicated; merged ones start checked.
pub fn build_rows(mut names: Vec<String>, unmerged: &BTreeSet<String>) -> Vec<BranchRow> {
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            let merged = !unmerged.contains(&name);
            BranchRow { name, merged, checked: merged }
        })
        .collect()
}

/// Every row is checked (false for no rows).
pub fn all_checked(rows: &[BranchRow]) -> bool {
    !rows.is_empty() && rows.iter().all(|r| r.checked)
}

/// Label of the select-all toggle.
pub fn toggle_all_label(rows: &[BranchRow]) -> &'static str {
    if all_checked(rows) { SELECT_NONE } else { SELECT_ALL }
}

/// Checks every row, or unchecks every row when all are checked.
pub fn toggle_all(rows: &mut [BranchRow]) {
    let target = !all_checked(rows);
    for row in rows {
        row.checked = target;
    }
}

/// Sets one row; `false` when `index` is out of range.
pub fn set_checked(rows: &mut [BranchRow], index: usize, checked: bool) -> bool {
    match rows.get_mut(index) {
        Some(row) => {
            row.checked = checked;
            true
        }
        None => false,
    }
}

/// Names of the checked rows, in row order.
pub fn checked_names(rows: &[BranchRow]) -> Vec<String> {
    rows.iter().filter(|r| r.checked).map(|r| r.name.clone()).collect()
}

pub fn checked_count(rows: &[BranchRow]) -> usize {
    rows.iter().filter(|r| r.checked).count()
}

/// The view's status line.
pub fn status_text(rows: &[BranchRow], root: &str) -> String {
    format!("{} of {} selected · {}", checked_count(rows), rows.len(), root)
}

/// Form field key of row `index`.
pub fn row_key(index: usize) -> String {
    format!("row:{index}")
}

/// Row index of a form field key made by [`row_key`].
pub fn parse_row_key(key: &str) -> Option<usize> {
    key.strip_prefix("row:")?.parse().ok()
}

/// The deepest root that is `path` or contains it (`/` or `\` separated).
pub fn repo_containing<'a>(roots: &'a [String], path: &str) -> Option<&'a str> {
    roots
        .iter()
        .map(String::as_str)
        .filter(|root| contains(root, path))
        .max_by_key(|root| root.trim_end_matches(['/', '\\']).len())
}

fn contains(root: &str, path: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    path.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

/// The repository to clean: the only one; else the one containing the file the
/// command was run on; else the one containing the project root; else none.
pub fn select_repository(roots: &[String], context_path: Option<&str>, project_root: &str) -> Option<String> {
    match roots {
        [] => None,
        [only] => Some(only.clone()),
        _ => context_path
            .and_then(|path| repo_containing(roots, path))
            .or_else(|| repo_containing(roots, project_root))
            .map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, merged: bool, checked: bool) -> BranchRow {
        BranchRow { name: name.into(), merged, checked }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn builds_sorted_rows_with_merged_ones_checked() {
        let unmerged: BTreeSet<String> = ["b".to_owned()].into();
        let rows = build_rows(strings(&["c", "b", "a", "c"]), &unmerged);
        assert_eq!(rows, vec![row("a", true, true), row("b", false, false), row("c", true, true)]);
    }

    #[test]
    fn toggle_label_follows_the_selection() {
        assert_eq!(toggle_all_label(&[]), "Select all");
        assert_eq!(toggle_all_label(&[row("a", true, true)]), "Select none");
        assert_eq!(toggle_all_label(&[row("a", true, true), row("b", false, false)]), "Select all");
    }

    #[test]
    fn toggle_all_checks_then_unchecks() {
        let mut rows = vec![row("a", true, true), row("b", false, false)];
        toggle_all(&mut rows);
        assert!(rows.iter().all(|r| r.checked));
        toggle_all(&mut rows);
        assert!(rows.iter().all(|r| !r.checked));
        let mut empty: Vec<BranchRow> = vec![];
        toggle_all(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn sets_single_rows() {
        let mut rows = vec![row("a", true, true), row("b", false, false)];
        assert!(set_checked(&mut rows, 1, true));
        assert!(set_checked(&mut rows, 0, false));
        assert!(!set_checked(&mut rows, 2, true));
        assert_eq!(checked_names(&rows), vec!["b"]);
        assert_eq!(checked_count(&rows), 1);
    }

    #[test]
    fn status_line() {
        let rows = vec![row("a", true, true), row("b", false, false)];
        assert_eq!(status_text(&rows, "/repo"), "1 of 2 selected · /repo");
    }

    #[test]
    fn row_keys_round_trip() {
        assert_eq!(row_key(7), "row:7");
        assert_eq!(parse_row_key("row:7"), Some(7));
        assert_eq!(parse_row_key("row:x"), None);
        assert_eq!(parse_row_key("header"), None);
    }

    #[test]
    fn finds_the_deepest_containing_root() {
        let roots = strings(&["/work", "/work/app", "/work/app-old/"]);
        assert_eq!(repo_containing(&roots, "/work/app/src/main.rs"), Some("/work/app"));
        assert_eq!(repo_containing(&roots, "/work/app"), Some("/work/app"));
        assert_eq!(repo_containing(&roots, "/work/app-old/x"), Some("/work/app-old/"));
        assert_eq!(repo_containing(&roots, "/work/apple"), Some("/work"));
        assert_eq!(repo_containing(&roots, "/elsewhere"), None);
        let windows = strings(&["C:\\src\\repo"]);
        assert_eq!(repo_containing(&windows, "C:\\src\\repo\\a.rs"), Some("C:\\src\\repo"));
    }

    #[test]
    fn selects_the_repository_like_the_original() {
        let one = strings(&["/a"]);
        assert_eq!(select_repository(&[], Some("/a/x"), "/a"), None);
        assert_eq!(select_repository(&one, None, "/elsewhere"), Some("/a".into()), "single repo wins");
        let two = strings(&["/p", "/p/sub"]);
        assert_eq!(select_repository(&two, Some("/p/sub/f.rs"), "/p"), Some("/p/sub".into()), "context file");
        assert_eq!(select_repository(&two, Some("/outside/f.rs"), "/p"), Some("/p".into()), "project root");
        assert_eq!(select_repository(&two, None, "/p/sub/deeper"), Some("/p/sub".into()));
        let siblings = strings(&["/p/a", "/p/b"]);
        assert_eq!(select_repository(&siblings, None, "/p"), None, "ambiguous");
    }
}
```
3. Final `src/ui.rs`:
```rust
//! The Branch Cleaner view as data. Pure: no host calls.

use crate::messages::{DELETE_SELECTED, EMPTY_HINT, HEADER, NO_BRANCHES, REFRESH};
use crate::model::{Session, checked_count, row_key, status_text, toggle_all_label};
use openidea_plugin::views::{Body, Button, Field, FieldValue, View};

pub const BUTTON_REFRESH: &str = "refresh";
pub const BUTTON_TOGGLE_ALL: &str = "toggle-all";
pub const BUTTON_DELETE: &str = "delete";
pub const HEADER_KEY: &str = "header";

/// The view for the loaded list, or the hint when nothing is loaded.
pub fn render(session: Option<&Session>) -> View {
    let refresh = Button::new(BUTTON_REFRESH, REFRESH).icon("refresh");
    let Some(session) = session else {
        return View::message(EMPTY_HINT).button(refresh);
    };
    let rows = &session.rows;
    let view = if rows.is_empty() {
        View::message(NO_BRANCHES)
    } else {
        let mut fields = vec![Field::new(HEADER_KEY, "", FieldValue::label(HEADER))];
        fields.extend(
            rows.iter().enumerate().map(|(i, r)| Field::new(&row_key(i), &r.name, FieldValue::Checkbox(r.checked))),
        );
        View::new(Body::Form(fields))
    };
    view.button(refresh)
        .button(Button::new(BUTTON_TOGGLE_ALL, toggle_all_label(rows)).enabled(!rows.is_empty()))
        .button(Button::new(BUTTON_DELETE, DELETE_SELECTED).enabled(checked_count(rows) > 0))
        .status(&status_text(rows, &session.root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BranchRow;

    fn session(rows: &[(&str, bool)]) -> Session {
        Session {
            root: "/repo".into(),
            rows: rows.iter().map(|&(n, c)| BranchRow { name: n.into(), merged: c, checked: c }).collect(),
        }
    }

    #[test]
    fn hint_when_nothing_is_loaded() {
        let view = render(None);
        assert_eq!(view.body, Body::Message(EMPTY_HINT.into()));
        assert_eq!(view.toolbar, vec![Button::new("refresh", "Refresh").icon("refresh")]);
        assert_eq!(view.status, None);
    }

    #[test]
    fn empty_list_disables_the_actions() {
        let view = render(Some(&session(&[])));
        assert_eq!(view.body, Body::Message(NO_BRANCHES.into()));
        assert_eq!(
            view.toolbar,
            vec![
                Button::new("refresh", "Refresh").icon("refresh"),
                Button::new("toggle-all", "Select all").enabled(false),
                Button::new("delete", "Delete selected").enabled(false),
            ]
        );
        assert_eq!(view.status.as_deref(), Some("0 of 0 selected · /repo"));
    }

    #[test]
    fn lists_branches_as_checkboxes() {
        let view = render(Some(&session(&[("a", false), ("b", true)])));
        assert_eq!(
            view.body,
            Body::Form(vec![
                Field::new("header", "", FieldValue::label(HEADER)),
                Field::new("row:0", "a", FieldValue::Checkbox(false)),
                Field::new("row:1", "b", FieldValue::Checkbox(true)),
            ])
        );
        assert_eq!(view.toolbar[1], Button::new("toggle-all", "Select all"));
        assert_eq!(view.toolbar[2], Button::new("delete", "Delete selected"));
        assert_eq!(view.status.as_deref(), Some("1 of 2 selected · /repo"));
    }

    #[test]
    fn all_checked_offers_select_none() {
        let view = render(Some(&session(&[("a", true)])));
        assert_eq!(view.toolbar[1], Button::new("toggle-all", "Select none"));
    }
}
```
4. Verify and commit `src/model.rs src/ui.rs src/lib.rs`.

**Success criteria.**
- `cargo test` → lib unit tests `25 passed`; `real_git` still passes.
- clippy and fmt clean.

**Commit message.** `feat: add branch selection model, repository choice and view rendering`

## Task 4: Batch deletion runner, summaries and restore payload (pure)

**Status:** Pending ⌛️

**Description.** `src/report.rs`: `Outcome::{Deleted { name, sha, forced }, Skipped { name }, Failed { name, reason }}`; `run_batch(names, cancelled, progress, delete)` — sequential, checks `cancelled()` before each branch, stops on `Err(Error::Cancelled)`, turns other errors into `Failed` and continues, returns `(outcomes, not_processed)`; `summarize(outcomes, not_processed) -> Summary { info, error, restore }`; `summarize_restore`; `count`, `name_list` (max 10 names); `RestorePlan { root, branches: Vec<(String, String)> }` with `encode_restore` (JSON, `None` above 64 KiB) and `decode_restore` (validation listed in Global Constraints). Keeping the loop pure makes cancellation testable (MockHost cannot cancel a task from inside a running call).

**Files.**
- Create: `src/report.rs`.
- Modify: `src/lib.rs` — add `pub mod report;` between `pub mod refs;` and `pub mod ui;`.

**Steps.**
1. TDD: tests + `todo!()` bodies, add module, `cargo test report::` → failing.
2. Final `src/report.rs`:
```rust
//! Deleting a batch of branches, and what to tell the user afterwards.
//! Pure: no host calls (the per-branch work is passed in).

use crate::refs::{is_object_id, is_safe_branch_name};
use openidea_plugin::Error;
use serde::{Deserialize, Serialize};

/// Names listed in a notification before "and N more".
pub const MAX_LISTED: usize = 10;
/// The host's limit on a notification action argument.
pub const MAX_ARGUMENT: usize = 64 << 10;

/// What happened to one selected branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Deleted; `sha` is the tip it pointed at, `forced` when `-D` was needed.
    Deleted {
        name: String,
        sha: String,
        forced: bool,
    },
    /// Not fully merged and the user declined the force delete.
    Skipped {
        name: String,
    },
    Failed {
        name: String,
        reason: String,
    },
}

/// Notification texts for a finished batch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Body of the Info notification; `None`: nothing to report.
    pub info: Option<String>,
    /// Body of the Error notification: one `name: reason` line per failure.
    pub error: Option<String>,
    /// `(name, sha)` of every deleted branch, for Restore.
    pub restore: Vec<(String, String)>,
}

/// What the Restore action carries: the repository and the deleted tips.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePlan {
    pub root: String,
    pub branches: Vec<(String, String)>,
}

/// Runs `delete` for each name in order. Stops when `cancelled()` is true before a
/// branch or `delete` returns [`Error::Cancelled`]; another error fails that branch
/// only. Returns the outcomes and how many names were not processed.
pub fn run_batch(
    names: &[String],
    mut cancelled: impl FnMut() -> bool,
    mut progress: impl FnMut(usize, &str),
    mut delete: impl FnMut(&str) -> Result<Outcome, Error>,
) -> (Vec<Outcome>, usize) {
    let mut outcomes = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if cancelled() {
            return (outcomes, names.len() - i);
        }
        progress(i, name);
        match delete(name) {
            Ok(outcome) => outcomes.push(outcome),
            Err(Error::Cancelled) => return (outcomes, names.len() - i),
            Err(e) => outcomes.push(Outcome::Failed { name: name.clone(), reason: e.to_string() }),
        }
    }
    (outcomes, 0)
}

/// `1 branch`, `2 branches`.
pub fn count(n: usize) -> String {
    if n == 1 { "1 branch".to_owned() } else { format!("{n} branches") }
}

/// `a, b, c`, cut after [`MAX_LISTED`] names: `…, and 3 more`.
pub fn name_list(names: &[String]) -> String {
    if names.len() <= MAX_LISTED {
        names.join(", ")
    } else {
        format!("{}, and {} more", names[..MAX_LISTED].join(", "), names.len() - MAX_LISTED)
    }
}

/// One line per item, cut after [`MAX_LISTED`] lines: `and 3 more`.
fn line_list(lines: &[String]) -> String {
    if lines.len() <= MAX_LISTED {
        lines.join("\n")
    } else {
        format!("{}\nand {} more", lines[..MAX_LISTED].join("\n"), lines.len() - MAX_LISTED)
    }
}

/// The notifications for a finished delete batch.
pub fn summarize(outcomes: &[Outcome], not_processed: usize) -> Summary {
    let (mut deleted, mut kept, mut failed, mut restore) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for outcome in outcomes {
        match outcome {
            Outcome::Deleted { name, sha, forced } => {
                deleted.push(if *forced { format!("{name} (forced)") } else { name.clone() });
                restore.push((name.clone(), sha.clone()));
            }
            Outcome::Skipped { name } => kept.push(name.clone()),
            Outcome::Failed { name, reason } => failed.push(format!("{name}: {reason}")),
        }
    }
    let mut info = Vec::new();
    if !deleted.is_empty() {
        info.push(format!("Deleted {}: {}", count(deleted.len()), name_list(&deleted)));
    }
    if !kept.is_empty() {
        info.push(format!("Kept {} not fully merged: {}", count(kept.len()), name_list(&kept)));
    }
    if not_processed > 0 {
        info.push(format!("Cancelled; {} not processed.", count(not_processed)));
    }
    Summary {
        info: (!info.is_empty()).then(|| info.join("\n")),
        error: (!failed.is_empty()).then(|| line_list(&failed)),
        restore,
    }
}

/// The notifications for a finished restore.
pub fn summarize_restore(restored: &[String], failed: &[(String, String)]) -> Summary {
    let failed: Vec<String> = failed.iter().map(|(name, reason)| format!("{name}: {reason}")).collect();
    Summary {
        info: (!restored.is_empty()).then(|| format!("Restored {}: {}", count(restored.len()), name_list(restored))),
        error: (!failed.is_empty()).then(|| line_list(&failed)),
        restore: Vec::new(),
    }
}

/// The Restore action argument; `None` when it would exceed [`MAX_ARGUMENT`].
pub fn encode_restore(plan: &RestorePlan) -> Option<String> {
    let json = serde_json::to_string(plan).ok()?;
    (json.len() <= MAX_ARGUMENT).then_some(json)
}

/// Reads and validates a Restore action argument.
pub fn decode_restore(arg: &str) -> Result<RestorePlan, String> {
    let plan: RestorePlan = serde_json::from_str(arg).map_err(|e| format!("invalid restore data: {e}"))?;
    if plan.root.is_empty() {
        return Err("invalid restore data: no repository".into());
    }
    if plan.branches.is_empty() {
        return Err("nothing to restore".into());
    }
    if let Some((name, _)) = plan.branches.iter().find(|(name, sha)| !is_safe_branch_name(name) || !is_object_id(sha)) {
        return Err(format!("invalid restore data for branch {name:?}"));
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn deleted(name: &str, forced: bool) -> Outcome {
        Outcome::Deleted { name: name.into(), sha: SHA.into(), forced }
    }

    #[test]
    fn batch_runs_every_branch_in_order() {
        let mut seen = Vec::new();
        let (outcomes, left) =
            run_batch(&names(&["a", "b"]), || false, |i, n| seen.push((i, n.to_owned())), |n| Ok(deleted(n, false)));
        assert_eq!(outcomes, vec![deleted("a", false), deleted("b", false)]);
        assert_eq!(left, 0);
        assert_eq!(seen, vec![(0, "a".to_owned()), (1, "b".to_owned())]);
    }

    #[test]
    fn batch_stops_when_cancelled() {
        let mut checks = 0;
        let (outcomes, left) = run_batch(
            &names(&["a", "b", "c"]),
            || {
                checks += 1;
                checks > 1
            },
            |_, _| {},
            |n| Ok(deleted(n, false)),
        );
        assert_eq!(outcomes, vec![deleted("a", false)]);
        assert_eq!(left, 2);
    }

    #[test]
    fn batch_stops_on_a_cancelled_call_and_records_other_errors() {
        let (outcomes, left) = run_batch(
            &names(&["a", "b", "c"]),
            || false,
            |_, _| {},
            |n| match n {
                "a" => Err(Error::Denied("process:git".into())),
                "b" => Err(Error::Cancelled),
                _ => Ok(deleted(n, false)),
            },
        );
        assert_eq!(
            outcomes,
            vec![Outcome::Failed { name: "a".into(), reason: "permission denied: process:git is not granted".into() }]
        );
        assert_eq!(left, 2);
    }

    #[test]
    fn counts_and_lists() {
        assert_eq!(count(1), "1 branch");
        assert_eq!(count(0), "0 branches");
        assert_eq!(count(3), "3 branches");
        assert_eq!(name_list(&names(&["a", "b"])), "a, b");
        let many: Vec<String> = (1..=12).map(|i| format!("b{i}")).collect();
        assert_eq!(name_list(&many), "b1, b2, b3, b4, b5, b6, b7, b8, b9, b10, and 2 more");
    }

    #[test]
    fn summarizes_a_mixed_batch() {
        let outcomes = vec![
            deleted("a", false),
            deleted("b", true),
            Outcome::Skipped { name: "c".into() },
            Outcome::Failed { name: "d".into(), reason: "error: boom".into() },
        ];
        let summary = summarize(&outcomes, 2);
        assert_eq!(
            summary.info.as_deref(),
            Some(
                "Deleted 2 branches: a, b (forced)\nKept 1 branch not fully merged: c\nCancelled; 2 branches not processed."
            )
        );
        assert_eq!(summary.error.as_deref(), Some("d: error: boom"));
        assert_eq!(summary.restore, vec![("a".to_owned(), SHA.to_owned()), ("b".to_owned(), SHA.to_owned())]);
    }

    #[test]
    fn summarizes_nothing() {
        assert_eq!(summarize(&[], 0), Summary::default());
    }

    #[test]
    fn caps_failure_lines() {
        let outcomes: Vec<Outcome> =
            (1..=11).map(|i| Outcome::Failed { name: format!("b{i}"), reason: "x".into() }).collect();
        let error = summarize(&outcomes, 0).error.unwrap();
        assert_eq!(error.lines().count(), 11);
        assert!(error.ends_with("b10: x\nand 1 more"), "{error}");
    }

    #[test]
    fn summarizes_a_restore() {
        let summary = summarize_restore(&names(&["a", "b"]), &[("c".into(), "fatal: exists".into())]);
        assert_eq!(summary.info.as_deref(), Some("Restored 2 branches: a, b"));
        assert_eq!(summary.error.as_deref(), Some("c: fatal: exists"));
        assert_eq!(summarize_restore(&[], &[]), Summary::default());
    }

    #[test]
    fn restore_plan_round_trips() {
        let plan = RestorePlan { root: "/repo".into(), branches: vec![("feature/x".into(), SHA.into())] };
        let arg = encode_restore(&plan).unwrap();
        assert_eq!(arg, format!(r#"{{"root":"/repo","branches":[["feature/x","{SHA}"]]}}"#));
        assert_eq!(decode_restore(&arg), Ok(plan));
    }

    #[test]
    fn oversized_restore_plan_is_dropped() {
        let branches = (0..2000).map(|i| (format!("feature/branch-{i}"), SHA.to_owned())).collect();
        assert_eq!(encode_restore(&RestorePlan { root: "/repo".into(), branches }), None);
    }

    #[test]
    fn rejects_bad_restore_data() {
        assert!(decode_restore("").is_err());
        assert!(decode_restore("{}").is_err());
        assert!(
            decode_restore(r#"{"root":"","branches":[["a","0123456789abcdef0123456789abcdef01234567"]]}"#).is_err()
        );
        assert_eq!(decode_restore(r#"{"root":"/r","branches":[]}"#), Err("nothing to restore".into()));
        assert!(decode_restore(&format!(r#"{{"root":"/r","branches":[["-D","{SHA}"]]}}"#)).is_err());
        assert!(decode_restore(r#"{"root":"/r","branches":[["a","HEAD"]]}"#).is_err());
    }
}
```
3. Verify and commit `src/report.rs src/lib.rs`.

**Success criteria.**
- `cargo test` → lib unit tests `36 passed`; `real_git` passes.
- clippy and fmt clean.

**Commit message.** `feat: summarize deletion outcomes and encode restore data`

## Task 5: List branches in the Branch Cleaner tool window

**Status:** Pending ⌛️

**Description.** Host glue for listing. `src/git.rs`: `Git::new(&project, &root).run(args)` = `git -C <root> <args>` via `host::run_command`; `LoadError::{GitMissing(String), GitUnsupported, Failed(String), Host(Error)}`; `load(&git, &task)` runs version check → branch listing → (only if there are candidates) not-merged listing, checking `task.is_cancelled()` and reporting progress `(1|2, Some(3))` between calls, and returns sorted rows. `src/lib.rs`: `BranchCleaner { session: Option<Session> }`.
- Command `delete-old-branches` → `open()`: `resolve(ctx)` picks the project and repository (roots = `git_action_context().repositories` if non-empty, else `project.vcs_roots()`; context path = first `selected_paths()` entry, else the active editor's path; then `select_repository`). None → Error notification `Cannot List Branches` / `Can't find git repository`, return `Ok(None)` (no exception, fixes the original). Otherwise `load()` inside task `Loading branch info...`; success → store session, `reveal_view("branches")`; failure → notification (see Global Constraints), session cleared; `Denied`/`Cancelled` are returned as `Err`. Always `refresh_view("branches")` at the end.
- View: `render` → `ui::render(session)`. `handle`: `Field(row:<i>, "true"|"false")` → `set_checked`; `Button("toggle-all")` → `toggle_all`; `Button("refresh")` → reload the shown repository (or resolve from context when nothing is shown); anything else ignored; every event ends with `refresh_view("branches")`. The `delete` button is wired in Task 6 (ignored until then).
- `restore-branches` still returns `Err("not implemented yet")`.

**Files.**
- Create: `src/git.rs`, `tests/common/mod.rs`, `tests/listing.rs`.
- Modify: `src/lib.rs` (replace entirely).

**Steps.**
1. TDD: create the test harness and the listing tests first; `cargo test --test listing` fails to compile (missing `session`/flows) — that is the red step.
2. `tests/common/mod.rs` (the fake git also answers the delete/restore commands used by Tasks 6–7):
```rust
//! A mock IDE with a scripted git, shared by the integration tests.
#![allow(dead_code)]

use git_branch_cleaner::BranchCleaner;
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
        sha: format!("{:0>40}", name.len()),
    }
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
}

impl Default for FakeGit {
    fn default() -> Self {
        Self { version: "git version 2.54.0\n".into(), branches: Vec::new(), unmerged_error: None, delete_error: None }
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

    pub fn run(&mut self, args: &[String]) -> Result<ProcessOutput, Error> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let ["-C", ROOT, rest @ ..] = args.as_slice() else { panic!("git without -C {ROOT}: {args:?}") };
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
            ["branch", "-D", name] => self.remove(name),
            ["branch", name, sha] => {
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
    let host = MockHost::install().with_capabilities(&["project.read", "vcs.read", "process:git"]);
    host.set_project_root(Some(ROOT));
    host.set_vcs_repositories(vec![RepositoryInfo { root: ROOT.into(), ..Default::default() }]);
    let git = Rc::new(RefCell::new(git));
    let handler = git.clone();
    host.on_process("git", move |args, _stdin| handler.borrow_mut().run(args));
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

/// `git` arguments after `-C /repo`, in call order.
pub fn git_calls(host: &MockHost) -> Vec<Vec<String>> {
    host.process_runs().into_iter().map(|r| r.args[2..].to_vec()).collect()
}

pub fn row(name: &str, checked: bool) -> (String, bool) {
    (name.to_owned(), checked)
}
```
3. `tests/listing.rs`:
```rust
//! Listing branches: the command, the view and its selection (MockHost).

mod common;

use common::*;
use git_branch_cleaner::{BranchCleaner, COMMAND_DELETE_OLD_BRANCHES, VIEW};
use openidea_plugin::mock::{MockHost, Notification};
use openidea_plugin::views::{Button, ViewEvent, Views};
use openidea_plugin::{Error, GitActionContext, NotificationLevel, Plugin, RepositoryInfo};

fn open(plugin: &mut BranchCleaner, host: &MockHost) -> Result<Option<String>, Error> {
    plugin.run_command(COMMAND_DELETE_OLD_BRANCHES, &host.invocation(), None)
}

fn error(title: &str, body: &str) -> Notification {
    Notification { level: NotificationLevel::Error, title: title.into(), body: body.into() }
}

#[test]
fn lists_candidates_sorted_with_merged_ones_checked() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();

    assert_eq!(open(&mut plugin, &host), Ok(None));

    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false), row("gone", true), row("zeta", true)]));
    assert_eq!(host.revealed_views(), vec![VIEW]);
    assert_eq!(host.refreshed_views(), vec![VIEW]);
    assert_eq!(host.tasks()[0].title, "Loading branch info...");
    assert!(host.tasks()[0].ended);
    assert!(host.notifications().is_empty());
    let calls = git_calls(&host);
    assert_eq!(calls[0], vec!["version"]);
    assert_eq!(
        calls[1],
        vec![
            "for-each-ref",
            "--format=%(refname)%09%(HEAD)%09%(upstream)%09%(upstream:track)%09%(worktreepath)",
            "refs/heads"
        ]
    );
    assert_eq!(calls[2], vec!["for-each-ref", "--no-merged=HEAD", "--format=%(refname)", "refs/heads"]);
    assert_eq!(calls.len(), 3);
    assert!(host.process_runs().iter().all(|r| r.program == "git" && r.cwd.as_deref() == Some(ROOT)));
}

#[test]
fn view_status_and_toolbar_reflect_the_selection() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    let view = plugin.render(VIEW, None, &host.invocation()).unwrap();
    assert_eq!(view.status.as_deref(), Some("2 of 3 selected · /repo"));
    assert_eq!(view.toolbar[1], Button::new("toggle-all", "Select all"));
    assert_eq!(view.toolbar[2], Button::new("delete", "Delete selected"));
}

#[test]
fn no_candidates_shows_a_message_and_skips_the_merge_check() {
    let (host, _git) = install(FakeGit {
        branches: vec![branch("main").head(), branch("tracked").upstream("refs/remotes/origin/tracked", "")],
        ..FakeGit::default()
    });
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    assert_eq!(rows(&mut plugin, &host), Err("No local branches without a tracked branch.".into()));
    assert_eq!(host.revealed_views(), vec![VIEW]);
    assert_eq!(git_calls(&host).len(), 2);
}

#[test]
fn checkbox_and_select_all_events_update_the_rows() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();
    let ctx = host.invocation();

    plugin.handle(VIEW, ViewEvent::Field("row:0".into(), "true".into()), &ctx).unwrap();
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", true), row("gone", true), row("zeta", true)]));
    let view = plugin.render(VIEW, None, &ctx).unwrap();
    assert_eq!(view.toolbar[1], Button::new("toggle-all", "Select none"));

    plugin.handle(VIEW, ViewEvent::Button("toggle-all".into()), &ctx).unwrap();
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false), row("gone", false), row("zeta", false)]));
    let view = plugin.render(VIEW, None, &ctx).unwrap();
    assert_eq!(view.toolbar[2], Button::new("delete", "Delete selected").enabled(false));

    plugin.handle(VIEW, ViewEvent::Button("toggle-all".into()), &ctx).unwrap();
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", true), row("gone", true), row("zeta", true)]));

    plugin.handle(VIEW, ViewEvent::Field("row:9".into(), "true".into()), &ctx).unwrap();
    plugin.handle(VIEW, ViewEvent::Field("header".into(), "x".into()), &ctx).unwrap();
    assert_eq!(host.refreshed_views().len(), 6, "open + one per event");
}

#[test]
fn refresh_reloads_the_shown_repository() {
    let (host, git) = install(sample());
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    git.borrow_mut().branches.push(branch("beta"));
    plugin.handle(VIEW, ViewEvent::Button("refresh".into()), &host.invocation()).unwrap();

    assert_eq!(
        rows(&mut plugin, &host),
        Ok(vec![row("alpha", false), row("beta", true), row("gone", true), row("zeta", true)])
    );
}

#[test]
fn shows_a_hint_before_anything_is_loaded() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();
    assert_eq!(
        rows(&mut plugin, &host),
        Err("Run \"Delete Old Branches...\" from the Git branches popup or the Tools menu to list branches.".into())
    );
    assert!(host.process_runs().is_empty());
}

#[test]
fn missing_git_is_reported() {
    let host = MockHost::install().with_capabilities(&["project.read", "vcs.read", "process:git"]);
    host.set_project_root(Some(ROOT));
    host.set_vcs_repositories(vec![RepositoryInfo { root: ROOT.into(), ..Default::default() }]);
    host.on_process("git", |_, _| Err(Error::Failed("No such file or directory".into())));
    let mut plugin = BranchCleaner::default();

    assert_eq!(open(&mut plugin, &host), Ok(None));

    assert_eq!(
        host.notifications(),
        vec![error("Cannot Find Git", "Cannot find git executable.\nNo such file or directory")]
    );
    assert!(host.revealed_views().is_empty());
}

#[test]
fn old_git_is_not_supported() {
    let (host, _git) = install(FakeGit { version: "git version 2.22.5\n".into(), ..sample() });
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    assert_eq!(
        host.notifications(),
        vec![error("Cannot Find Git", "Your version of git is not supported. Git 2.23 or newer is required.")]
    );
    assert_eq!(git_calls(&host).len(), 1);
}

#[test]
fn no_repository_is_reported_without_running_git() {
    let (host, _git) = install(sample());
    host.set_vcs_repositories(vec![]);
    let mut plugin = BranchCleaner::default();

    assert_eq!(open(&mut plugin, &host), Ok(None));

    assert_eq!(host.notifications(), vec![error("Cannot List Branches", "Can't find git repository")]);
    assert!(host.process_runs().is_empty());
    assert!(host.revealed_views().is_empty());
}

#[test]
fn a_failing_merge_check_fails_closed() {
    let (host, _git) =
        install(FakeGit { unmerged_error: Some("fatal: malformed object name HEAD".into()), ..sample() });
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    assert_eq!(host.notifications(), vec![error("Cannot List Branches", "fatal: malformed object name HEAD")]);
    assert!(host.revealed_views().is_empty());
    assert!(rows(&mut plugin, &host).is_err(), "nothing listed, nothing pre-checked");
}

#[test]
fn a_denied_git_grant_is_returned() {
    let (host, _git) = install(sample());
    let host = host.with_capabilities(&["project.read", "vcs.read"]);
    let mut plugin = BranchCleaner::default();

    assert_eq!(open(&mut plugin, &host), Err(Error::Denied("process:git".into())));
    assert!(host.notifications().is_empty());
}

#[test]
fn the_git_menu_chooses_among_several_repositories() {
    let (host, _git) = install(sample());
    let host = host.with_git_action_context(GitActionContext { repositories: vec![ROOT.into()], branch: None });
    host.set_project_root(Some("/"));
    host.set_vcs_repositories(vec![
        RepositoryInfo { root: ROOT.into(), ..Default::default() },
        RepositoryInfo { root: "/other".into(), ..Default::default() },
    ]);
    let mut plugin = BranchCleaner::default();
    open(&mut plugin, &host).unwrap();

    assert_eq!(rows(&mut plugin, &host).unwrap().len(), 3);
}

#[test]
fn refresh_without_a_list_loads_the_repository_in_context() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();

    plugin.handle(VIEW, ViewEvent::Button("refresh".into()), &host.invocation()).unwrap();

    assert_eq!(rows(&mut plugin, &host).unwrap().len(), 3);
    assert!(host.revealed_views().is_empty(), "the view is already showing");
}
```
4. `src/git.rs` (listing part only; Task 6 appends `delete_branch`):
```rust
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
```
5. Replace `src/lib.rs` with:
```rust
//! Git Branch Cleaner: deletes local branches whose upstream is missing or gone.
//! Host glue lives here and in `git`; `refs`, `model`, `report` and `ui` are pure.

pub mod git;
pub mod messages;
pub mod model;
pub mod refs;
pub mod report;
pub mod ui;

use crate::git::{Git, LoadError};
use crate::messages::*;
use crate::model::{Session, parse_row_key, select_repository, set_checked, toggle_all};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, NotificationLevel, Plugin, Project, host, register_plugin};

pub const VIEW: &str = "branches";
pub const COMMAND_DELETE_OLD_BRANCHES: &str = "delete-old-branches";
pub const COMMAND_RESTORE_BRANCHES: &str = "restore-branches";

#[derive(Default)]
pub struct BranchCleaner {
    /// The loaded list; lost when the instance is reclaimed (the view then shows a hint).
    session: Option<Session>,
}

impl Plugin for BranchCleaner {
    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            COMMAND_DELETE_OLD_BRANCHES => self.open(ctx).map(|()| None),
            COMMAND_RESTORE_BRANCHES => Err("not implemented yet".into()),
            _ => Err(format!("unknown command {id}").into()),
        }
    }
}

impl Views for BranchCleaner {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(ui::render(self.session.as_ref()))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        let result = match event {
            ViewEvent::Field(key, value) => {
                if let (Some(session), Some(index)) = (self.session.as_mut(), parse_row_key(&key)) {
                    set_checked(&mut session.rows, index, value == "true");
                }
                Ok(())
            }
            ViewEvent::Button(id) if id == ui::BUTTON_TOGGLE_ALL => {
                if let Some(session) = self.session.as_mut() {
                    toggle_all(&mut session.rows);
                }
                Ok(())
            }
            ViewEvent::Button(id) if id == ui::BUTTON_REFRESH => self.refresh(ctx),
            _ => Ok(()),
        };
        host::refresh_view(VIEW);
        result
    }
}

impl BranchCleaner {
    /// "Delete Old Branches...": load the list of the repository in context and show it.
    fn open(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let Some((project, root)) = resolve(ctx)? else {
            host::notify(NotificationLevel::Error, LIST_FAILED_TITLE, NO_REPOSITORY_BODY);
            return Ok(());
        };
        self.load(&project, root)?;
        if self.session.is_some() {
            host::reveal_view(VIEW)?;
        }
        host::refresh_view(VIEW);
        Ok(())
    }

    /// Reloads the shown repository, or the one in context when nothing is shown.
    fn refresh(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let target = match (&self.session, ctx.project()) {
            (Some(session), Some(project)) => Some((project, session.root.clone())),
            _ => resolve(ctx)?,
        };
        let Some((project, root)) = target else {
            host::notify(NotificationLevel::Error, LIST_FAILED_TITLE, NO_REPOSITORY_BODY);
            return Ok(());
        };
        self.load(&project, root)
    }

    /// Loads the list in a task; on failure notifies and forgets the old list.
    fn load(&mut self, project: &Project, root: String) -> Result<(), Error> {
        let task = host::begin_task(LOADING_TASK, true);
        let result = git::load(&Git::new(project, &root), &task);
        drop(task);
        match result {
            Ok(rows) => {
                self.session = Some(Session { root, rows });
                Ok(())
            }
            Err(e) => {
                self.session = None;
                report_load_error(e)
            }
        }
    }
}

/// The window's project and the repository to clean, `None` when there is none.
fn resolve(ctx: &Invocation) -> Result<Option<(Project, String)>, Error> {
    let Some(project) = ctx.project() else { return Ok(None) };
    let roots = match ctx.git_action_context() {
        Some(git) if !git.repositories.is_empty() => git.repositories,
        _ => project.vcs_roots()?,
    };
    let context_path = ctx.selected_paths().into_iter().next().or_else(|| ctx.editor().map(|e| e.path()));
    let root = select_repository(&roots, context_path.as_deref(), &project.root()?);
    Ok(root.map(|root| (project, root)))
}

/// Notifies about a load failure; host errors are returned instead.
fn report_load_error(e: LoadError) -> Result<(), Error> {
    let (title, body) = match e {
        LoadError::GitMissing(detail) => (GIT_MISSING_TITLE, format!("{GIT_MISSING_BODY}\n{detail}")),
        LoadError::GitUnsupported => (GIT_MISSING_TITLE, GIT_UNSUPPORTED_BODY.to_owned()),
        LoadError::Failed(message) => (LIST_FAILED_TITLE, message),
        LoadError::Host(e) => return Err(e),
    };
    host::notify(NotificationLevel::Error, title, &body);
    Ok(())
}

register_plugin!(BranchCleaner, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    use openidea_plugin::views::Body;

    #[test]
    fn the_view_starts_with_a_hint() {
        let host = MockHost::install();
        let view = BranchCleaner::default().render(VIEW, None, &host.invocation()).unwrap();
        assert_eq!(view.body, Body::Message(EMPTY_HINT.into()));
    }

    #[test]
    fn unknown_views_and_commands_fail() {
        let host = MockHost::install();
        let mut plugin = BranchCleaner::default();
        assert_eq!(plugin.render("other", None, &host.invocation()).unwrap_err(), Error::NotFound("other".into()));
        assert!(plugin.run_command("nope", &host.invocation(), None).is_err());
    }
}
```
6. Verify and commit `src/git.rs src/lib.rs tests/common/mod.rs tests/listing.rs`.

**Success criteria.**
- `cargo test` → lib unit tests `36 passed`, `listing` `13 passed`, `real_git` `1 passed`.
- clippy and fmt clean.
- Tests prove: sorted candidates with merged ones pre-checked; current, live-upstream and other-worktree branches excluded; exact git argv; task `Loading branch info...` started and ended; no-repo / missing git / old git / failing merge check each notify and reveal nothing (fail closed); `Denied` propagates; Git-menu context picks the repository; refresh reloads.

**Commit message.** `feat: list deletable branches in the Branch Cleaner tool window`

## Task 6: Delete selected branches (safe delete, confirmed force delete)

**Status:** Pending ⌛️

**Description.** `git::delete_branch(&git, name) -> Result<Outcome, Error>`: `rev-parse --verify --quiet refs/heads/<name>` (tip for Restore; failure → `Failed("branch not found")`) → `branch -d` (success → `Deleted { forced: false }`) → on failure `merge-base --is-ancestor refs/heads/<name> HEAD`: status 1 means `-d` refused an unmerged branch → `host::confirm(FORCE_TITLE, force_body(name))` → yes: `branch -D` (`Deleted { forced: true }` or `Failed(stderr)`), no: `Skipped`; any other status → `Failed(<-d failure text>)` without prompting. This is locale-independent (no stderr parsing). `BranchCleaner::delete_selected` (toolbar `delete`): checked names in row order → task `Deleting branches...` → `run_batch` (cancellation between branches, progress `report(i, Some(total), Some(name))`) → `notify_deleted`: Info `Delete Old Branches` with the summary body and a `Restore` action (command `restore-branches`, JSON argument) when anything was deleted, plain Info otherwise; Error `Branch Deletion Failed` with one line per failure → reload the list (new `Loading branch info...` task) → view refreshed by `handle`.

**Files.**
- Create: `tests/deleting.rs`.
- Modify: `src/git.rs`, `src/lib.rs`.

**Steps.**
1. TDD: add `tests/deleting.rs`; `cargo test --test deleting` fails (delete button ignored).
```rust
//! Deleting the selected branches (MockHost).

mod common;

use common::*;
use git_branch_cleaner::{BranchCleaner, COMMAND_DELETE_OLD_BRANCHES, VIEW};
use openidea_plugin::mock::{MockHost, Notification};
use openidea_plugin::views::{ViewEvent, Views};
use openidea_plugin::{NotificationAction, NotificationLevel, Plugin};

fn opened(git: FakeGit) -> (MockHost, std::rc::Rc<std::cell::RefCell<FakeGit>>, BranchCleaner) {
    let (host, git) = install(git);
    let mut plugin = BranchCleaner::default();
    plugin.run_command(COMMAND_DELETE_OLD_BRANCHES, &host.invocation(), None).unwrap();
    (host, git, plugin)
}

fn press(plugin: &mut BranchCleaner, host: &MockHost, button: &str) {
    plugin.handle(VIEW, ViewEvent::Button(button.into()), &host.invocation()).unwrap();
}

fn check(plugin: &mut BranchCleaner, host: &MockHost, index: usize, checked: bool) {
    let event = ViewEvent::Field(format!("row:{index}"), checked.to_string());
    plugin.handle(VIEW, event, &host.invocation()).unwrap();
}

fn deleting_calls(host: &MockHost) -> Vec<Vec<String>> {
    git_calls(host).into_iter().filter(|c| c[0] != "version" && c[0] != "for-each-ref").collect()
}

fn calls(items: &[&[&str]]) -> Vec<Vec<String>> {
    items.iter().map(|c| c.iter().map(|s| (*s).to_owned()).collect()).collect()
}

const GONE_SHA: &str = "0000000000000000000000000000000000000004";
const ZETA_SHA: &str = "0000000000000000000000000000000000000004";
const ALPHA_SHA: &str = "0000000000000000000000000000000000000005";

#[test]
fn deletes_merged_branches_with_a_safe_delete() {
    let (host, git, mut plugin) = opened(sample());

    press(&mut plugin, &host, "delete");

    assert_eq!(
        deleting_calls(&host),
        calls(&[
            &["rev-parse", "--verify", "--quiet", "refs/heads/gone"],
            &["branch", "-d", "gone"],
            &["rev-parse", "--verify", "--quiet", "refs/heads/zeta"],
            &["branch", "-d", "zeta"],
        ])
    );
    let notes = host.notifications_with_actions();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0].notification,
        Notification {
            level: NotificationLevel::Info,
            title: "Delete Old Branches".into(),
            body: "Deleted 2 branches: gone, zeta".into(),
        }
    );
    assert_eq!(
        notes[0].actions,
        vec![
            NotificationAction::new("Restore", "restore-branches")
                .argument(format!(r#"{{"root":"/repo","branches":[["gone","{GONE_SHA}"],["zeta","{ZETA_SHA}"]]}}"#))
        ]
    );
    let titles: Vec<String> = host.tasks().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, vec!["Loading branch info...", "Deleting branches...", "Loading branch info..."]);
    assert_eq!(host.tasks()[1].reports, vec![(0, Some(2), Some("gone".into())), (1, Some(2), Some("zeta".into()))]);
    assert!(git.borrow().branches.iter().all(|b| b.name != "gone" && b.name != "zeta"));
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false)]), "reloaded after deleting");
}

#[test]
fn an_unmerged_branch_is_force_deleted_after_confirmation() {
    let (host, _git, mut plugin) = opened(sample());
    check(&mut plugin, &host, 0, true);
    host.answer_next_prompt(Some(&["ok"]));

    press(&mut plugin, &host, "delete");

    assert_eq!(
        deleting_calls(&host)[..4],
        calls(&[
            &["rev-parse", "--verify", "--quiet", "refs/heads/alpha"],
            &["branch", "-d", "alpha"],
            &["merge-base", "--is-ancestor", "refs/heads/alpha", "HEAD"],
            &["branch", "-D", "alpha"],
        ])[..]
    );
    let body = &host.notifications()[0].body;
    assert_eq!(body, "Deleted 3 branches: alpha (forced), gone, zeta");
    assert!(host.notifications_with_actions()[0].actions[0].argument.as_deref().unwrap().contains(ALPHA_SHA));
    assert_eq!(rows(&mut plugin, &host), Err("No local branches without a tracked branch.".into()));
}

#[test]
fn a_declined_force_delete_keeps_the_branch() {
    let (host, git, mut plugin) = opened(sample());
    check(&mut plugin, &host, 0, true);
    // No scripted answer: the confirmation is dismissed.

    press(&mut plugin, &host, "delete");

    assert!(!deleting_calls(&host).iter().any(|c| c[..2] == ["branch", "-D"]));
    assert_eq!(host.notifications()[0].body, "Deleted 2 branches: gone, zeta\nKept 1 branch not fully merged: alpha");
    assert!(git.borrow().branches.iter().any(|b| b.name == "alpha"));
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false)]));
}

#[test]
fn other_git_failures_are_reported_without_forcing() {
    let (host, _git, mut plugin) = opened(FakeGit {
        delete_error: Some(("zeta".into(), "error: cannot lock ref 'refs/heads/zeta'".into())),
        ..sample()
    });

    press(&mut plugin, &host, "delete");

    assert_eq!(
        deleting_calls(&host)[2..],
        calls(&[
            &["rev-parse", "--verify", "--quiet", "refs/heads/zeta"],
            &["branch", "-d", "zeta"],
            &["merge-base", "--is-ancestor", "refs/heads/zeta", "HEAD"],
        ])[..]
    );
    assert_eq!(
        host.notifications(),
        vec![
            Notification {
                level: NotificationLevel::Info,
                title: "Delete Old Branches".into(),
                body: "Deleted 1 branch: gone".into()
            },
            Notification {
                level: NotificationLevel::Error,
                title: "Branch Deletion Failed".into(),
                body: "zeta: error: cannot lock ref 'refs/heads/zeta'".into()
            },
        ]
    );
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false), row("zeta", true)]));
}

#[test]
fn nothing_checked_deletes_nothing() {
    let (host, _git, mut plugin) = opened(sample());
    check(&mut plugin, &host, 1, false);
    check(&mut plugin, &host, 2, false);

    press(&mut plugin, &host, "delete");

    assert!(deleting_calls(&host).is_empty());
    assert!(host.notifications().is_empty());
    assert_eq!(host.tasks().len(), 1, "only the initial load");
}
```
2. `src/git.rs`: add two imports and append `delete_branch`. The import block becomes:
```rust
use crate::messages::{FORCE_TITLE, force_body};
use crate::model::{BranchRow, build_rows};
use crate::refs::{self, failure_message, succeeded};
use crate::report::Outcome;
use openidea_plugin::host::{self, Command};
use openidea_plugin::{Error, ProcessOutput, Project, Task};
```
Append at the end of the file:
```rust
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
```
3. `src/lib.rs` edits:
   - Replace the `use crate::model::…` line and the `use openidea_plugin::{…}` line, and add the `report` import, so the imports read:
```rust
use crate::git::{Git, LoadError};
use crate::messages::*;
use crate::model::{Session, checked_names, parse_row_key, select_repository, set_checked, toggle_all};
use crate::report::{RestorePlan, Summary, encode_restore, run_batch, summarize};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Error, Invocation, NotificationAction, NotificationLevel, Plugin, Project, host, register_plugin,
};
```
   - In `Views::handle`, add after the `BUTTON_REFRESH` arm:
```rust
            ViewEvent::Button(id) if id == ui::BUTTON_DELETE => self.delete_selected(ctx),
```
   - Add this method to `impl BranchCleaner`, after `load`:
```rust
    /// "Delete selected": deletes the checked branches, reports, reloads.
    fn delete_selected(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let Some(session) = &self.session else { return Ok(()) };
        let names = checked_names(&session.rows);
        if names.is_empty() {
            return Ok(());
        }
        let root = session.root.clone();
        let project = ctx.project().ok_or_else(|| Error::Invalid("no project in this window".into()))?;
        let git = Git::new(&project, &root);
        let task = host::begin_task(DELETING_TASK, true);
        let total = names.len() as u32;
        let (outcomes, not_processed) = run_batch(
            &names,
            || task.is_cancelled(),
            |i, name| task.report(i as u32, Some(total), Some(name)),
            |name| git::delete_branch(&git, name),
        );
        drop(task);
        notify_deleted(&summarize(&outcomes, not_processed), &root)?;
        self.load(&project, root)
    }
```
   - Add this free function after `report_load_error`:
```rust
/// The batch's Info notification (with Restore when something was deleted) and Error one.
fn notify_deleted(summary: &Summary, root: &str) -> Result<(), Error> {
    if let Some(body) = &summary.info {
        let plan = RestorePlan { root: root.to_owned(), branches: summary.restore.clone() };
        match (!plan.branches.is_empty()).then(|| encode_restore(&plan)).flatten() {
            Some(arg) => host::notify_with_actions(
                NotificationLevel::Info,
                DELETED_TITLE,
                body,
                &[NotificationAction::new(RESTORE_ACTION, COMMAND_RESTORE_BRANCHES).argument(arg)],
            )?,
            None => host::notify(NotificationLevel::Info, DELETED_TITLE, body),
        }
    }
    if let Some(body) = &summary.error {
        host::notify(NotificationLevel::Error, DELETE_FAILED_TITLE, body);
    }
    Ok(())
}
```
4. Verify and commit `src/git.rs src/lib.rs tests/deleting.rs`.

**Success criteria.**
- `cargo test` → lib `36 passed`, `deleting` `5 passed`, `listing` `13 passed`, `real_git` `1 passed`.
- Tests prove: merged branches deleted with `-d` only; unmerged branch force-deleted only after a confirmed prompt (`merge-base` then `-D`); declined prompt keeps it and the summary says `Kept 1 branch not fully merged: alpha`; a non-merge `-d` failure is reported without prompting; nothing checked → no git calls, no notification; Restore action carries the exact JSON; tasks `Loading…`, `Deleting…`, `Loading…`; list reloaded.
- clippy and fmt clean.

**Commit message.** `feat: delete selected branches with safe delete and confirmed force delete`

## Task 7: Restore deleted branches from the notification

**Status:** Pending ⌛️

**Description.** Command `restore-branches` (hidden; run by the notification's `Restore` button with the JSON argument): `decode_restore` (invalid → `Err(Error::Invalid(..))`, no git run) → task `Restoring branches...` (not cancellable) → `git -C <root> branch <name> <sha>` per branch → Info `Branches Restored` (`Restored N branch(es): …`) and/or Error `Branch Restore Failed` (`name: reason` lines) → if the view shows the same repository, reload and refresh it.

**Files.**
- Create: `tests/restoring.rs`.
- Modify: `src/lib.rs`.

**Steps.**
1. TDD: add `tests/restoring.rs`; `cargo test --test restoring` fails (`not implemented yet`).
```rust
//! Restoring deleted branches from the notification's Restore action (MockHost).

mod common;

use common::*;
use git_branch_cleaner::{BranchCleaner, COMMAND_DELETE_OLD_BRANCHES, COMMAND_RESTORE_BRANCHES, VIEW};
use openidea_plugin::mock::{MockHost, Notification};
use openidea_plugin::views::{ViewEvent, Views};
use openidea_plugin::{Error, NotificationLevel, Plugin};

/// Opens the list, deletes the pre-checked branches and returns the Restore argument.
fn delete_defaults(host: &MockHost, plugin: &mut BranchCleaner) -> String {
    plugin.run_command(COMMAND_DELETE_OLD_BRANCHES, &host.invocation(), None).unwrap();
    plugin.handle(VIEW, ViewEvent::Button("delete".into()), &host.invocation()).unwrap();
    host.notifications_with_actions()[0].actions[0].argument.clone().unwrap()
}

fn restore(plugin: &mut BranchCleaner, host: &MockHost, arg: Option<&str>) -> Result<Option<String>, Error> {
    plugin.run_command(COMMAND_RESTORE_BRANCHES, &host.invocation(), arg)
}

#[test]
fn restore_recreates_the_deleted_branches_and_reloads() {
    let (host, git, mut plugin) = {
        let (host, git) = install(sample());
        (host, git, BranchCleaner::default())
    };
    let arg = delete_defaults(&host, &mut plugin);
    let before = host.process_runs().len();

    assert_eq!(restore(&mut plugin, &host, Some(&arg)), Ok(None));

    let calls: Vec<Vec<String>> = git_calls(&host)[before..].to_vec();
    assert_eq!(calls[0], vec!["branch", "gone", "0000000000000000000000000000000000000004"]);
    assert_eq!(calls[1], vec!["branch", "zeta", "0000000000000000000000000000000000000004"]);
    assert_eq!(
        host.notifications().last(),
        Some(&Notification {
            level: NotificationLevel::Info,
            title: "Branches Restored".into(),
            body: "Restored 2 branches: gone, zeta".into(),
        })
    );
    assert!(git.borrow().branches.iter().any(|b| b.name == "gone"));
    assert_eq!(host.tasks().iter().filter(|t| t.title == "Restoring branches...").count(), 1);
    assert_eq!(rows(&mut plugin, &host), Ok(vec![row("alpha", false), row("gone", true), row("zeta", true)]));
}

#[test]
fn restore_reports_branches_that_cannot_be_recreated() {
    let (host, git) = install(sample());
    let mut plugin = BranchCleaner::default();
    let arg = delete_defaults(&host, &mut plugin);
    git.borrow_mut().branches.push(branch("zeta"));

    restore(&mut plugin, &host, Some(&arg)).unwrap();

    let notes = host.notifications();
    assert_eq!(notes[notes.len() - 2].body, "Restored 1 branch: gone");
    assert_eq!(
        notes[notes.len() - 1],
        Notification {
            level: NotificationLevel::Error,
            title: "Branch Restore Failed".into(),
            body: "zeta: fatal: a branch named 'zeta' already exists".into(),
        }
    );
}

#[test]
fn restore_rejects_bad_arguments_without_running_git() {
    let (host, _git) = install(sample());
    let mut plugin = BranchCleaner::default();

    assert!(matches!(restore(&mut plugin, &host, None), Err(Error::Invalid(_))));
    let unsafe_name = r#"{"root":"/repo","branches":[["--upload-pack=x","0000000000000000000000000000000000000004"]]}"#;
    assert!(matches!(restore(&mut plugin, &host, Some(unsafe_name)), Err(Error::Invalid(_))));
    assert!(host.process_runs().is_empty());
}
```
2. `src/lib.rs` edits:
   - `use crate::report::…` becomes:
```rust
use crate::report::{RestorePlan, Summary, decode_restore, encode_restore, run_batch, summarize, summarize_restore};
```
   - `Plugin::run_command` becomes:
```rust
    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            COMMAND_DELETE_OLD_BRANCHES => self.open(ctx).map(|()| None),
            COMMAND_RESTORE_BRANCHES => self.restore(ctx, arg).map(|()| None),
            _ => Err(format!("unknown command {id}").into()),
        }
    }
```
   - Add this method to `impl BranchCleaner`, after `delete_selected`:
```rust
    /// The Restore action: re-creates deleted branches at their old tips.
    fn restore(&mut self, ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
        let plan = decode_restore(arg.unwrap_or_default()).map_err(Error::Invalid)?;
        let project = ctx.project().ok_or_else(|| Error::Invalid("no project in this window".into()))?;
        let git = Git::new(&project, &plan.root);
        let task = host::begin_task(RESTORING_TASK, false);
        let (mut restored, mut failed) = (Vec::new(), Vec::new());
        for (i, (name, sha)) in plan.branches.iter().enumerate() {
            task.report(i as u32, Some(plan.branches.len() as u32), Some(name));
            match git.run(&["branch", name, sha]) {
                Ok(out) if refs::succeeded(&out) => restored.push(name.clone()),
                Ok(out) => failed.push((name.clone(), refs::failure_message(&out))),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => failed.push((name.clone(), e.to_string())),
            }
        }
        drop(task);
        let Summary { info, error, .. } = summarize_restore(&restored, &failed);
        if let Some(body) = info {
            host::notify(NotificationLevel::Info, RESTORED_TITLE, &body);
        }
        if let Some(body) = error {
            host::notify(NotificationLevel::Error, RESTORE_FAILED_TITLE, &body);
        }
        if self.session.as_ref().is_some_and(|s| s.root == plan.root) {
            self.load(&project, plan.root)?;
            host::refresh_view(VIEW);
        }
        Ok(())
    }
```
3. The complete `src/lib.rs` after this task must equal:
```rust
//! Git Branch Cleaner: deletes local branches whose upstream is missing or gone.
//! Host glue lives here and in `git`; `refs`, `model`, `report` and `ui` are pure.

pub mod git;
pub mod messages;
pub mod model;
pub mod refs;
pub mod report;
pub mod ui;

use crate::git::{Git, LoadError};
use crate::messages::*;
use crate::model::{Session, checked_names, parse_row_key, select_repository, set_checked, toggle_all};
use crate::report::{RestorePlan, Summary, decode_restore, encode_restore, run_batch, summarize, summarize_restore};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    Error, Invocation, NotificationAction, NotificationLevel, Plugin, Project, host, register_plugin,
};

pub const VIEW: &str = "branches";
pub const COMMAND_DELETE_OLD_BRANCHES: &str = "delete-old-branches";
pub const COMMAND_RESTORE_BRANCHES: &str = "restore-branches";

#[derive(Default)]
pub struct BranchCleaner {
    /// The loaded list; lost when the instance is reclaimed (the view then shows a hint).
    session: Option<Session>,
}

impl Plugin for BranchCleaner {
    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            COMMAND_DELETE_OLD_BRANCHES => self.open(ctx).map(|()| None),
            COMMAND_RESTORE_BRANCHES => self.restore(ctx, arg).map(|()| None),
            _ => Err(format!("unknown command {id}").into()),
        }
    }
}

impl Views for BranchCleaner {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(ui::render(self.session.as_ref()))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        let result = match event {
            ViewEvent::Field(key, value) => {
                if let (Some(session), Some(index)) = (self.session.as_mut(), parse_row_key(&key)) {
                    set_checked(&mut session.rows, index, value == "true");
                }
                Ok(())
            }
            ViewEvent::Button(id) if id == ui::BUTTON_TOGGLE_ALL => {
                if let Some(session) = self.session.as_mut() {
                    toggle_all(&mut session.rows);
                }
                Ok(())
            }
            ViewEvent::Button(id) if id == ui::BUTTON_REFRESH => self.refresh(ctx),
            ViewEvent::Button(id) if id == ui::BUTTON_DELETE => self.delete_selected(ctx),
            _ => Ok(()),
        };
        host::refresh_view(VIEW);
        result
    }
}

impl BranchCleaner {
    /// "Delete Old Branches...": load the list of the repository in context and show it.
    fn open(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let Some((project, root)) = resolve(ctx)? else {
            host::notify(NotificationLevel::Error, LIST_FAILED_TITLE, NO_REPOSITORY_BODY);
            return Ok(());
        };
        self.load(&project, root)?;
        if self.session.is_some() {
            host::reveal_view(VIEW)?;
        }
        host::refresh_view(VIEW);
        Ok(())
    }

    /// Reloads the shown repository, or the one in context when nothing is shown.
    fn refresh(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let target = match (&self.session, ctx.project()) {
            (Some(session), Some(project)) => Some((project, session.root.clone())),
            _ => resolve(ctx)?,
        };
        let Some((project, root)) = target else {
            host::notify(NotificationLevel::Error, LIST_FAILED_TITLE, NO_REPOSITORY_BODY);
            return Ok(());
        };
        self.load(&project, root)
    }

    /// Loads the list in a task; on failure notifies and forgets the old list.
    fn load(&mut self, project: &Project, root: String) -> Result<(), Error> {
        let task = host::begin_task(LOADING_TASK, true);
        let result = git::load(&Git::new(project, &root), &task);
        drop(task);
        match result {
            Ok(rows) => {
                self.session = Some(Session { root, rows });
                Ok(())
            }
            Err(e) => {
                self.session = None;
                report_load_error(e)
            }
        }
    }

    /// "Delete selected": deletes the checked branches, reports, reloads.
    fn delete_selected(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let Some(session) = &self.session else { return Ok(()) };
        let names = checked_names(&session.rows);
        if names.is_empty() {
            return Ok(());
        }
        let root = session.root.clone();
        let project = ctx.project().ok_or_else(|| Error::Invalid("no project in this window".into()))?;
        let git = Git::new(&project, &root);
        let task = host::begin_task(DELETING_TASK, true);
        let total = names.len() as u32;
        let (outcomes, not_processed) = run_batch(
            &names,
            || task.is_cancelled(),
            |i, name| task.report(i as u32, Some(total), Some(name)),
            |name| git::delete_branch(&git, name),
        );
        drop(task);
        notify_deleted(&summarize(&outcomes, not_processed), &root)?;
        self.load(&project, root)
    }

    /// The Restore action: re-creates deleted branches at their old tips.
    fn restore(&mut self, ctx: &Invocation, arg: Option<&str>) -> Result<(), Error> {
        let plan = decode_restore(arg.unwrap_or_default()).map_err(Error::Invalid)?;
        let project = ctx.project().ok_or_else(|| Error::Invalid("no project in this window".into()))?;
        let git = Git::new(&project, &plan.root);
        let task = host::begin_task(RESTORING_TASK, false);
        let (mut restored, mut failed) = (Vec::new(), Vec::new());
        for (i, (name, sha)) in plan.branches.iter().enumerate() {
            task.report(i as u32, Some(plan.branches.len() as u32), Some(name));
            match git.run(&["branch", name, sha]) {
                Ok(out) if refs::succeeded(&out) => restored.push(name.clone()),
                Ok(out) => failed.push((name.clone(), refs::failure_message(&out))),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => failed.push((name.clone(), e.to_string())),
            }
        }
        drop(task);
        let Summary { info, error, .. } = summarize_restore(&restored, &failed);
        if let Some(body) = info {
            host::notify(NotificationLevel::Info, RESTORED_TITLE, &body);
        }
        if let Some(body) = error {
            host::notify(NotificationLevel::Error, RESTORE_FAILED_TITLE, &body);
        }
        if self.session.as_ref().is_some_and(|s| s.root == plan.root) {
            self.load(&project, plan.root)?;
            host::refresh_view(VIEW);
        }
        Ok(())
    }
}

/// The window's project and the repository to clean, `None` when there is none.
fn resolve(ctx: &Invocation) -> Result<Option<(Project, String)>, Error> {
    let Some(project) = ctx.project() else { return Ok(None) };
    let roots = match ctx.git_action_context() {
        Some(git) if !git.repositories.is_empty() => git.repositories,
        _ => project.vcs_roots()?,
    };
    let context_path = ctx.selected_paths().into_iter().next().or_else(|| ctx.editor().map(|e| e.path()));
    let root = select_repository(&roots, context_path.as_deref(), &project.root()?);
    Ok(root.map(|root| (project, root)))
}

/// Notifies about a load failure; host errors are returned instead.
fn report_load_error(e: LoadError) -> Result<(), Error> {
    let (title, body) = match e {
        LoadError::GitMissing(detail) => (GIT_MISSING_TITLE, format!("{GIT_MISSING_BODY}\n{detail}")),
        LoadError::GitUnsupported => (GIT_MISSING_TITLE, GIT_UNSUPPORTED_BODY.to_owned()),
        LoadError::Failed(message) => (LIST_FAILED_TITLE, message),
        LoadError::Host(e) => return Err(e),
    };
    host::notify(NotificationLevel::Error, title, &body);
    Ok(())
}

/// The batch's Info notification (with Restore when something was deleted) and Error one.
fn notify_deleted(summary: &Summary, root: &str) -> Result<(), Error> {
    if let Some(body) = &summary.info {
        let plan = RestorePlan { root: root.to_owned(), branches: summary.restore.clone() };
        match (!plan.branches.is_empty()).then(|| encode_restore(&plan)).flatten() {
            Some(arg) => host::notify_with_actions(
                NotificationLevel::Info,
                DELETED_TITLE,
                body,
                &[NotificationAction::new(RESTORE_ACTION, COMMAND_RESTORE_BRANCHES).argument(arg)],
            )?,
            None => host::notify(NotificationLevel::Info, DELETED_TITLE, body),
        }
    }
    if let Some(body) = &summary.error {
        host::notify(NotificationLevel::Error, DELETE_FAILED_TITLE, body);
    }
    Ok(())
}

register_plugin!(BranchCleaner, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    use openidea_plugin::views::Body;

    #[test]
    fn the_view_starts_with_a_hint() {
        let host = MockHost::install();
        let view = BranchCleaner::default().render(VIEW, None, &host.invocation()).unwrap();
        assert_eq!(view.body, Body::Message(EMPTY_HINT.into()));
    }

    #[test]
    fn unknown_views_and_commands_fail() {
        let host = MockHost::install();
        let mut plugin = BranchCleaner::default();
        assert_eq!(plugin.render("other", None, &host.invocation()).unwrap_err(), Error::NotFound("other".into()));
        assert!(plugin.run_command("nope", &host.invocation(), None).is_err());
    }
}
```
4. Verify and commit `src/lib.rs tests/restoring.rs`.

**Success criteria.**
- `cargo test` → lib `36 passed`, `deleting` `5`, `listing` `13`, `real_git` `1`, `restoring` `3` — all passing.
- clippy and fmt clean.

**Commit message.** `feat: restore deleted branches from the notification`

## Task 8: README, license and package verification

**Status:** Pending ⌛️

**Description.** Document usage, permissions, build steps and attribution; add the Apache-2.0 license text; build, check and pack the plugin. Attribution: the port is a clean-room re-implementation from a functional description (no code copied), so Apache-2.0 imposes no obligations, but credit the original and state non-affiliation (Apache-2.0 §6 grants no trademark rights).

**Files.**
- Create: `README.md`, `LICENSE`.

**Steps.**
1. `LICENSE`: copy the standard Apache License 2.0 text from the OpenIDEA checkout cargo already fetched: `cp "$(ls -d ~/.cargo/git/checkouts/openidea-*/*/LICENSE | head -1)" LICENSE`; check `head -3 LICENSE` shows `Apache License` / `Version 2.0, January 2004` and `wc -l LICENSE` is about 202. Do not download it from the web.
2. `README.md` (underlined "setext" headings keep `#` lines out of this plan's code blocks; write them as-is):
```markdown
Git Branch Cleaner
==================

An [OpenIDEA](https://github.com/l0ng-ai/openidea) plugin that deletes local Git branches you no longer need: branches that have no upstream, or whose upstream branch is gone from the remote.

Usage
-----

1. Run **Delete Old Branches...** from the Git branches popup, the **Tools** menu or Find Action.
2. The **Branch Cleaner** tool window lists the local branches without a tracked branch: no upstream configured, or an upstream that no longer exists (`[gone]`). The current branch and branches checked out in other worktrees are never listed. Branches already merged into HEAD are checked; the others are unchecked.
3. Adjust the checkboxes (**Select all** / **Select none** toggles every row), then press **Delete selected**.
   - Each branch is deleted with `git branch -d`. If git refuses because the branch is not fully merged into HEAD, you are asked before it is force-deleted with `git branch -D`.
   - Deletion runs as a cancellable background task; a notification lists what was deleted, kept or failed.
4. **Restore** in that notification re-creates the deleted branches at the commits they pointed to.

Which repository: from the Git branches popup, the popup's repository; otherwise the only repository of the project, else the one containing the selected file or the active editor, else the one containing the project root (the same rules choose when the popup offers several).

Requirements: OpenIDEA 0.1.59 or newer (plugin API 1.22) and git 2.23 or newer.

Permissions
-----------

| Capability | Why |
|---|---|
| `project.read` | Finds the project's root folder to pick the repository. |
| `vcs.read` | Lists the project's Git repositories and the repository chosen in the Git menu. |
| `process:git` (high risk) | Runs `git` to list branches, check which are merged into HEAD, delete the ones you select and restore them. |

Development
-----------

~~~sh
rustup target add wasm32-wasip2
cargo test                      # unit tests, MockHost flow tests, real-git contract test
cargo clippy --all-targets -- -D warnings
openidea-plugin build           # -> dist/plugin.wasm, validated like an install
openidea-plugin link            # load this folder: Settings › Plugins › Review Permissions… › Allow
openidea-plugin pack            # -> bartek.git-branch-cleaner-0.1.0.oiplugin
~~~

Layout: `src/refs.rs`, `src/model.rs`, `src/report.rs` and `src/ui.rs` are pure logic (no IDE calls); `src/git.rs` and `src/lib.rs` talk to the IDE through the `openidea-plugin` SDK.

Credits
-------

Git Branch Cleaner ports the feature set of [gitcleaner](https://github.com/polivkadev/gitcleaner) by Pavel Polivka, an IntelliJ plugin licensed under the Apache License 2.0. This is an independent re-implementation written from a description of its behaviour; no code was copied. It is not affiliated with or endorsed by the original author.

License
-------

Apache License 2.0, see [LICENSE](LICENSE).
```
3. Verify:
   - `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
   - `openidea-plugin build` → ends with `ok`, shows `plugin API 1.22`.
   - `openidea-plugin check` → `ok`.
   - `openidea-plugin pack` → `-> bartek.git-branch-cleaner-0.1.0.oiplugin (…, unsigned)`; then `openidea-plugin check bartek.git-branch-cleaner-0.1.0.oiplugin` → `ok`. Leave the `.oiplugin` file in place (git-ignored).
4. Commit `README.md LICENSE`.
5. In the final report, list this manual IDE check for the user (agents cannot drive the IDE): `openidea-plugin link`; Settings › Plugins › Git Branch Cleaner › Review Permissions… › Allow; in a scratch repository with a merged local-only branch, an unmerged one and a branch whose upstream is gone: run Git branches popup › Delete Old Branches...; check the Branch Cleaner window (header, sorted rows, pre-checks, toggle label, status line, keyboard Space toggles a checkbox), delete with the force prompt, press Restore in the notification.

**Success criteria.**
- All tests green (`36 + 13 + 5 + 3 + 1`), clippy and fmt clean.
- `openidea-plugin build`, `check` (folder and `.oiplugin`) print `ok`.
- `README.md` contains the credit line to gitcleaner by Pavel Polivka (Apache-2.0) and the non-affiliation sentence; `LICENSE` is Apache-2.0.

**Commit message.** `docs: add README with usage and gitcleaner attribution, and license`

## Unresolved Questions

1. Plugin id publisher prefix: `bartek.git-branch-cleaner` assumed. The prefix must equal the marketplace publisher id to sign/publish (`publisher acme signs only acme.*`); change it in `plugin.toml` before the first public release.
2. License: Apache-2.0 assumed (same as the original and the OpenIDEA SDK). Confirm.
3. Commit `docs/research/` and `docs/plans/` to the repo? They are untracked and no task stages them.
4. `homepage`/`authors` left out of `plugin.toml` (repository URL and author line unknown).
5. Branches whose upstream is a local branch (`branch.<x>.remote = .`) have a live upstream and are not listed; the original probably listed them (spec unsure). Acceptable?
6. Not exercised in a running IDE, only checked against the v0.1.59 host and frontend source: the `branch` icon name, the look of the Form header label, `confirm` from a view toolbar button, and `git -C <root>` with the process grant. Task 8's manual check covers them. If the IDE answers `confirm` with `invalid: can only ask the user from a command or event`, the force-delete prompt needs a redesign (for example confirming inside a web dialog). That is not planned.
7. UI is a tool window on the right side (the original used a modal dialog). Change `location` in `plugin.toml` if you prefer `bottom`.
