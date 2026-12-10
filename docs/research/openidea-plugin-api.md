# OpenIDEA plugin API — reference for `git-branch-cleaner`

Sources (read 2026-12-10):
- Context7 `/l0ng-ai/openidea` (primary), `/websites/deepwiki_l0ng-ai_openidea` (secondary).
- Repo `l0ng-ai/openidea` @ `main` commit `43ccdb0`: `docs/en/plugins/**`, `plugins/README.md` (authoritative full guide), `wit/*.wit`, `sdk/rust/openidea-plugin/src/*.rs`, `crates/ide-plugin/tests/fixtures/*`, `crates/ide-host/src/bin/openidea-plugin/main.rs`.
- Registry `l0ng-ai/openidea-plugins` + third-party `gimso2x/openidea-git-graph` (closest real-world sample).

Status: plugin system is **preview**. Latest released API **1.22.0** = OpenIDEA **0.1.59** (tag `v0.1.59`). `main` = API 1.23.0 (unreleased; components built from `main` will NOT load in released IDEs).

---

## 1. Plugin types — which fits

| Kind | Contains | Code |
|---|---|---|
| Data-only | `plugin.toml` + data (themes, icon themes, languages, menus, keymaps, settings, templates, snippets) | none |
| Code plugin | above + **WebAssembly component** (`wasm = "dist/plugin.wasm"`), WASI preview 2, runs in wasmtime | yes |

- Code = WASM component targeting WIT world `plugin` (package `openidea:plugin@<ver>`, in `wit/`).
- **Rust SDK `openidea-plugin`** (`sdk/rust/openidea-plugin`) is "the supported way". Other component toolchains (`componentize-py`, `jco componentize`, TinyGo) "can target the same world" — no JS/TS SDK, no typed bindings shipped.
- **No JS/TS/React frontend plugin type.** IDE frontend is React, but plugins never run in it. Plugin UI = declarative data rendered by IDE, or a sandboxed web page (iframe) that talks to the WASM code via `postMessage`.
- Docs rule (boundaries.mdx): "the frontend presents and interacts; Rust owns data, I/O … The frontend never touches the disk, starts a process…".

**Fit for git-branch-cleaner:** Rust code plugin (WASM) + `process:git` + a tool window (declarative `views` or `web` view). Exactly how `gimso2x.git-graph` is built.

---

## 2. Project layout & manifest

Scaffold (`openidea-plugin new <dir> --id acme.hello`, template `command`) writes:

| File | What |
|---|---|
| `plugin.toml` | manifest |
| `Cargo.toml` | `cdylib` crate depending on SDK |
| `src/lib.rs` | commands + unit tests against mock host |
| `README.md`, `.gitignore` | |

Built component goes to `dist/plugin.wasm`. Web pages live in a subfolder (e.g. `web/index.html`); its directory is packaged/signed. Translations: `locales/<tag>.json`.

Fixture `Cargo.toml` (copy pattern):
```toml
[package]
name = "openidea-plugin-hello"
version = "0.1.0"
edition = "2024"
publish = false

# Standalone: not a member of the IDE workspace (different target).
[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
openidea-plugin = { git = "https://github.com/l0ng-ai/openidea", tag = "v0.1.59" }  # scaffold uses the tool's release tag

[profile.release]
opt-level = "s"
lto = true
strip = true
codegen-units = 1
panic = "abort"
```
SDK crate: `openidea-plugin` v`0.1.0`, `publish = false` (not on crates.io; git/path dep only), edition 2024, deps `serde`, `serde_json`, `wit-bindgen 0.63` (wasm only). `rlib` in crate-type enables native `cargo test`.

### `plugin.toml` — file name is fixed, at package root

Full example (docs/en/plugins/manifest.mdx):
```toml
id = "acme.word-tools"
name = "Word Tools"
version = "1.2.0"
description = "Counts and transforms words."
authors = ["You <you@example.com>"]
homepage = "https://example.com"
license = "MIT"
change-notes = "1.2.0 — adds Shout."
categories = ["tools"]
icon = "icon.svg"
icon-dark = "icon_dark.svg"
engines.openidea = "^1.2"
wasm = "dist/plugin.wasm"
activation = ["on-language:markdown"]

[capabilities]
required = ["editor.read", "editor.write"]
optional = ["net:api.example.com"]

[[contributes.commands]]
id = "count"
title = "Word Tools: Count Words"
category = "Word Tools"
when = "editorFocus"

[[contributes.keymaps]]
command = "count"
key = "Ctrl+Alt+C"
mac = "Meta+Alt+C"
```

Top-level fields:

| Field | Req | Notes |
|---|---|---|
| `id` | yes | segments `[a-z0-9][a-z0-9_-]*` joined by `.`, ≤64 chars; part before first `.` = publisher namespace (signed pkg must match publisher) |
| `name` | yes | display name |
| `version` | yes | semver |
| `description` / `description-file` | no | Markdown; `-file` needs `^1.18` |
| `authors` | no | list of strings |
| `homepage`, `license` | no | |
| `change-notes` / `change-notes-file` | no | What's New |
| `categories` | no | ≤3 of `languages, themes, icon-themes, linters, vcs, ai, frameworks, tools, other` → use `["vcs"]` |
| `icon`, `icon-dark` | no | package SVG ≤16 KiB, sanitised; `^1.2` |
| `engines.openidea` | yes | semver req on plugin API, e.g. `"^1.4"` |
| `wasm` | no | component path; omit for data-only |
| `activation` | no | needs `wasm` |
| `[capabilities]` | no | `required`, `optional`, `[capabilities.reasons]` (API 1.19) |
| `[contributes]` | no | contribution points |

Unknown top-level fields = error. Manifest validated as a whole; one invalid contribution → nothing installs. Inside IDE a command's action id is `plugin.<plugin id>.<command id>`. Item ids: `[a-z0-9][a-z0-9._-]*`, ≤64.

### Activation events (lazy load; no `activation` → loads on first command)

| Event | Fires when |
|---|---|
| `on-command:<id>` | that command runs (implied for every command); `on-command:*` = any |
| `on-language:<id>` | file of language opened |
| `on-file:<glob>` | matching project file opened |
| `on-view:<id>` | plugin's view/custom editor shown |
| `on-schedule:<secs>` | every N s (≥60), `scheduled` event |
| `on-event:<kind>` | workbench event (e.g. `vcs-changed`) |
| `on-startup-finished` | shortly after workbench ready (use sparingly) |

Instance unloaded after **5 min idle**.

### Contribution points (relevant subset; full table in manifest.mdx)

| Point | Declaration | Code |
|---|---|---|
| `commands` | `id`, `title`, `category?`, `when?`, `icon?` (1.4), `hidden?` (1.22) | to run |
| `menus` | `menu`, `command`, `when?`, `view?`, `submenu?` | no |
| `keymaps` | `command`, `key`, `mac?`, `when?` (Escape only) | no |
| `statusBar` | `id`, `text?`, `icon?`, `iconDark?`(1.21), `tooltip?`, `command?`, `align?`, `priority?` | no |
| `settings` | `schema` (JSON file) or `pages` (1.3), `title?` | no |
| `views` | `id`, `title`, `icon?`, `location`, `web?`, `group?`, `when?` | without `web` |
| `dialogs` | `id`, `title`, `web`, `width`, `height` (1.18; `popup` 1.21) | no |
| `secrets`, `providers`, `customEditors`, `editorPanels`, `overlays`, `commitChecks`, `mcpTools`, … | see manifest.mdx | |

Capability ids that `engines` must admit: see §8.

---

## 3. CLI / build / dev-load

Install tool (Rust via rustup required; `wasm32-wasip2` target auto-added):
```sh
cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin
# match a release: add --tag v0.1.59
openidea-plugin --version   # tool version + plugin API it checks against
```

Usage (from `main.rs` USAGE):
```
new <dir> [--template T] [--id ID] [--name NAME] [--sdk PATH]   T = command (default), theme, icon-theme, language
build [dir] [--debug]   compile to dist/plugin.wasm (cargo build --release --target wasm32-wasip2) and check it
check [dir|package]     validate as the IDE would install it
link [dir] / unlink [dir] / links
keygen <key-file>
endorse <new-public-key> --key F --publisher ID
pack [dir] [--key F --publisher ID] [--out FILE]   → <id>-<version>.oiplugin
index <dir> [...] / merge <index> <other-index> --keep ID
env: OPENIDEA_PLUGINS_DIR   (default: ai.l0ng.openidea/plugins in app data dir)
```

Edit loop: change `src/lib.rs`/`plugin.toml` → `openidea-plugin build` → Settings › Plugins › **Reload from disk** (or **Reload Plugins** action). Linked plugins also auto-reload shortly after files in their folder change. First run: Settings › Plugins → plugin under **Linked for development** shows **Needs permission** → **Review Permissions…** → **Allow**.

Install routes: marketplace, **Install Plugin from Disk…** (folder), **Install Plugin from Package File…** (`.oiplugin`/`.zip`), `openidea-plugin link`, project plugins in `<project>/.openidea/plugins/<name>/` (trusted projects only).

Version pinning: build against SDK tag of the **oldest** IDE release you support; component's built-for API version must be ≤ IDE's.

---

## 4. Entry point & lifecycle

```rust
// sdk/rust/openidea-plugin/src/lib.rs
pub trait Plugin: 'static {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> { Ok(()) }   // per new instance; subscribe + restore state
    fn deactivate(&mut self) {}                                              // before instance dropped
    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error>;
    fn handle_events(&mut self, _events: &[Event], _ctx: &Invocation) {}
}
register_plugin!(MyPlugin);              // type must be Plugin + Default
register_plugin!(MyPlugin, views);       // + view-provider export (needed for code-rendered views / web-view messages)
```

Quickstart code (verbatim):
```rust
use openidea_plugin::{Error, Invocation, NotificationLevel, Plugin, host, register_plugin};

#[derive(Default)]
pub struct Main { greetings: u32 }

impl Plugin for Main {
    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "say-hello" => {
                self.greetings += 1;
                let body = format!("Hello #{} from Hello!", self.greetings);
                host::notify(NotificationLevel::Info, "Hello", &body);
                Ok(None)
            }
            "line-count" => {
                let editor = ctx.editor().ok_or("no file is open")?;
                let text = editor.document()?.text;
                Ok(Some(format!("{} lines in {}", text.lines().count(), editor.path())))
            }
            _ => Err(format!("unknown command {id}").into()),
        }
    }
}
register_plugin!(Main);
```

- `Ok(Some(text))` shown to user; `Ok(None)` nothing. Error → "`<title>` failed: …". `Error::Cancelled` / `Error::Denied` not counted as failures. `"msg".into()` = `Error::Failed`.
- `Invocation`: `project()`, `editor()`, `selected_paths()`, `git_action_context()` (1.21, `vcs.read`).
- Lifecycle states: Enabled / Running / Disabled / Needs permission / Failed (3 crashes in a row).
- Activate example:
```rust
fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
    host::subscribe(EventKind::FileSaved)?;
    self.count = host::storage::get("count")?.and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok(())
}
```

### Limits (architecture.mdx)
| Limit | Value |
|---|---|
| Commands, events, activation, deactivation | **5 s** wall clock |
| Call with open task (`begin_task`) | 60 s, renewed by each `report`/`is_cancelled` |
| CPU | ~5·10⁹ wasm instr per call |
| Memory | 256 MiB |
| Idle | reclaimed after 5 min |
Waiting on `pick`/`input`/`confirm` doesn't count. All 1.x calls synchronous. One actor thread per plugin; calls never concurrent.

---

## 5. Contribution points for this plugin

### Commands
```toml
[[contributes.commands]]
id = "count"                          # [a-z0-9][a-z0-9._-]*
title = "Word Tools: Count Words"
category = "Word Tools"
when = "editorFocus"                  # optional enablement
```
`when` keys: `editorFocus`, `editorLangId == x`, `workspaceContains:<path>`, `plugin.<plugin-id>.<key>` (set via `host::set_context`).

### Menus (`[[contributes.menus]]`)
| `menu` | Where | API |
|---|---|---|
| `editor.context`, `projectView.context`, `editorTab.context`, `tools` (main **Tools** menu) | | 1.0 |
| `viewItem.context` (needs `view`) | right-click on items of plugin's own tree/list/table view | 1.2 |
| `commit.message` | | 1.3 |
| `editor.title`, `mainToolbar`, `problems.context`, `searchResults.context` | | 1.4 |
| `services.context`, `services.toolbar` | | 1.18 |
| `openIn` | | 1.19 |
| **`git.branches.popup`** | top Git branch popup | **1.21** |
| **`git.branch.context`** | context menu of local & remote-tracking branch rows (shared by popup and Git Log Branches pane) | **1.21** |
| `runConsole.toolbar`, `customEditor.toolbar` | | 1.21 |

```toml
[[contributes.menus]]
menu = "git.branches.popup"
command = "compare-release"

[[contributes.menus]]
menu = "git.branch.context"
command = "compare-branch"
```
In a Git-menu command, `ctx.git_action_context()` → `Option<GitActionContext>`:
```rust
pub struct GitActionBranch { pub name: String, pub full_ref: String, pub remote: bool }   // e.g. refs/heads/release
pub struct GitActionContext { pub repositories: Vec<String>, pub branch: Option<GitActionBranch> }
```
Popup: `branch` = None, `repositories` = candidate roots. From Find Action/shortcut: no Git context. Needs `vcs.read`.
Submenus (1.3): entries with same `submenu = "Name"` grouped (context menus only).

### Keybindings
```toml
[[contributes.keymaps]]
command = "count"
key = "Ctrl+Alt+C"
mac = "Meta+Alt+C"
```
Every stroke except F-keys needs Ctrl/Alt/Meta. Plugin binding dropped if keystroke already used.

### Tool window
```toml
[[contributes.views]]
id = "todos"
title = "TODO Example"
icon = "search"            # IDE icon name or package SVG
location = "right"         # left, right (default), bottom, services (1.3)
# web = "web/index.html"   # page instead of code-rendered body
```
Extra fields: `group`, `when`, `secondary`, `detail` (1.3), `header = "none"` (1.3, web only). Showing it activates plugin (`on-view:<id>`).
Badge (1.21): `host::set_view_badge("view", Some("3"))` (≤4 chars).

### Dialogs (API 1.18) — web page in modal IDE dialog
```toml
[[contributes.dialogs]]
id = "preview"
title = "SQL Preview"
web = "web/preview.html"
width = 900                   # 320–1600
height = 600                  # 200–1200
```
Open with `host::reveal_view("preview")` (WIT `views.reveal`) from command/event of a window. Close via close button/Escape/`openidea.dialog.close()`; view gets `ViewEvent` with `event.closed()`. `popup = true` (1.21) = lightweight popup.

### Status bar
```toml
[[contributes.statusBar]]
id = "branch"
text = "main"
tooltip = "Current branch"
command = "refresh"
align = "right"
priority = 100
```
Code: `host::set_status_item(id, &StatusItem{text, tooltip, command})`, `set_window_status_item` (1.4), `set_status_item_menu` (1.14). ≤8 items.

### Settings pages — see §9.

---

## 6. UI API

Three options, all IDE-rendered or sandboxed. **No React components from plugins.**

### 6a. Declarative views (Rust `Views` trait, `register_plugin!(X, views)`)
```rust
pub trait Views {
    fn render(&mut self, view: &str, viewport: Option<Viewport>, ctx: &Invocation) -> Result<View, Error>;
    fn handle(&mut self, _view: &str, _event: ViewEvent, _ctx: &Invocation) -> Result<(), Error> { Ok(()) }
}
pub struct View { pub toolbar: Vec<Button>, pub body: Body, pub status: Option<String> }
// View::new(body).button(Button::new("refresh", "Refresh").icon("refresh")).status("12 items"); View::message(text)
// Button::new(id,label).icon(..).enabled(bool)
```
Bodies:
| Body | Notes |
|---|---|
| `Body::Message(text)` | empty states/errors |
| `Body::Tree(Vec<TreeItem>)` | `TreeItem::new(key,label).parent(..).icon(..).detail(..).expandable(bool)` |
| `Body::List(Vec<ListItem>)` | `ListItem::new(key,label).icon(..).detail(..)` |
| `Body::Form(Vec<Field>)` | `Field::new(key,label,FieldValue::{Text,Multiline,Checkbox(bool),Choice(opts,chosen)})`; 1.3: `FieldValue::label(text)`, `readonly_text(text, multiline)` |
| `Body::Table(Table)` | `Table { columns: Vec<String>, total_rows, first_row, rows: Vec<Vec<String>>, editable: bool }` — **string cells only, no checkbox column** |
| `Body::sortable_table(&table, sort)` | clickable headers; `ViewEvent::sort()` |
| `Body::Html(html)` | sandboxed frame; `openidea.postMessage/onMessage` |

Events (`ViewEvent`): `Button(id)`, `Activate(key)`, `Select(key)`, `Expand`, `Collapse`, `Field(key, value)` (`"true"/"false"` for checkboxes), `Cell{row,column,value}`, `InsertRow`, `DeleteRows(Vec<u32>)`, `Message(text)`, `Other{kind,data}`; helpers `table_select()`, `table_activate()`, `sort()`, `closed()`.
Re-render: `host::refresh_view(view)`. Bring to front: `host::reveal_view(view)`.
Right-click on list/tree/table items: `viewItem.context` menu with `view = "<id>"`; command `arg` = item key (table: decimal row index); `when` can test `viewItem`, `viewItemKind` (key up to first `:`).

**Checkbox list options (declarative):** (1) `Body::Form` with one `FieldValue::Checkbox` per branch (label = branch + classification text), toolbar buttons "Delete selected"/"Refresh", track `Field` events in plugin state; (2) `Body::Table` + `DeleteRows`/`table_select` (no checkboxes); (3) modal native `host::pick_many(title, &[PickItem])` → `Option<Vec<String>>` (no pre-checked state in API).

### 6b. Web views (`web = "web/index.html"` on a view/dialog)
- `<iframe sandbox="allow-scripts">`, opaque origin, **no network, no storage, no IDE API**; only package files; use relative paths (Vite: `base: "./"`).
- Bridge: `openidea.postMessage(text)` → `ViewEvent::Message(text)` in Rust `Views::handle`; Rust → page: `host::post_view_message(view, text)`; page receives via `openidea.onMessage(fn)`.
- Theme: CSS vars `--openidea-bg`, `--openidea-fg`, `--openidea-border`, `--openidea-accent`, `--openidea-danger`, `--openidea-font-ui`, …; `openidea.theme`, `openidea.onThemeChange(fn)`; root `data-theme="light|dark"`.
- Any JS framework OK inside page (it's just static files); **no OpenIDEA UI kit / component library for web pages** (only CSS variables).
- Real sample: `gimso2x.git-graph` = Rust `Views::render` returns `View::message(...)`, page drives everything via JSON `{op, seq, ...}` messages, plain JS (`web/app.js`).

### 6c. Native prompts (`host::`, from command/event of a window; waiting excluded from budget)
```rust
pub fn pick(title: &str, items: &[PickItem]) -> Result<Option<String>, Error>;
pub fn pick_many(title: &str, items: &[PickItem]) -> Result<Option<Vec<String>>, Error>;
pub fn input(prompt: &str, value: Option<&str>) -> Result<Option<String>, Error>;
pub fn confirm(title: &str, body: &str) -> Result<bool, Error>;   // OK → true; Cancel/Escape → false
pub struct PickItem { pub key: String, pub label: String, pub description: Option<String> }
```
WIT: "Works in a command/event of a window, or while resolving a selected code or file action in its editor's window; `invalid` otherwise." Whether declarative view events (`Button`, `Field`) count as "event of a window" — see UNVERIFIED.

---

## 7. Git / process / workspace access

### 7a. Built-in VCS API (`vcs` interface; methods on `Project`)
| SDK | Cap | Returns |
|---|---|---|
| `project.vcs_status()` | `vcs.read` | `Option<RepositoryStatus{root, branch: Option, commit, upstream: Option, ahead, behind, operation, changed_files}>` |
| `project.vcs_remotes()` | `vcs.read` | `Vec<(name, fetch_url)>` |
| `project.vcs_roots()` | `vcs.read` (1.16) | mapped worktree roots |
| `project.vcs_repository_at(path)` | `vcs.read` + trust (1.16) | `Option<RepositoryInfo{root, relative_path, branch, commit, upstream, ahead, remotes}>` |
| `project.vcs_log(path, limit)` | `vcs.read` + trust (1.4) | `Vec<CommitInfo>` ≤1000 |
| `project.vcs_blame`, `vcs_diff` | `vcs.read` + trust (1.4) | |
| `project.vcs_fetch()` | `vcs.write`, trusted | "Fetches all remotes (pruning deleted branches)"; long → call inside task |

**There is NO API to list branches, detect merged/gone, or delete branches.** (Confirmed against `wit/workspace.wit` `interface vcs`.) → must run `git` CLI.

### 7b. Process execution (`process` interface) — needs `process:git` (High risk)
```rust
use openidea_plugin::host::{self, Command};
// Command::new(program).arg(a).args(iter).env(name, value)
pub fn run_command(cmd: &Command, project: Option<&Project>, stdin: Option<&str>) -> Result<ProcessOutput, Error>;  // API 1.3
pub fn run_captured(cmd, project, stdin, options: Option<ProcessOptions>) -> Result<ProcessOutput, Error>;       // 1.15
pub fn start(cmd: &Command, project: Option<&Project>) -> Result<Child, Error>;                                  // 1.3, ≤8 handles
impl Project { pub fn run_process(&self, program: &str, args: &[String], stdin: Option<&str>) -> Result<ProcessOutput, Error>; } // 1.0
pub fn run_process(program, args, stdin)  // runs in plugin data dir, not project
pub struct ProcessOutput { pub status: Option<i32> /* None = killed by signal */, pub stdout: String, pub stderr: String }
```
Rules (capabilities.mdx):
- Declare program name (`process:git`). On grant IDE resolves it on `PATH` of the project machine, records content hash, re-checks before every start (replaced binary → re-approval).
- Runs **in project root of a trusted project**; never through a shell. `env` only adds vars (existing name → error).
- Output ≤16 MiB default (`run_captured` up to 128 MiB). Cancelled with task/call.
- User may pick another executable in Settings › Plugins; plugin keeps calling `git`.
- Remote projects: runs on remote machine.

Pattern from git-graph (`src/lib.rs`):
```rust
fn run_git(project: &Project, args: &[&str]) -> Result<openidea_plugin::ProcessOutput, Error> {
    let mut cmd = Command::new("git").args(["-c", "core.quotepath=false"]);
    cmd = cmd.args(args.iter().copied());
    host::run_command(&cmd, Some(project), None)
}
// delete: run_git_ok(project, &["branch", if force {"-D"} else {"-d"}, &name])
```
It also validates args (`validate_safe_arg` rejects `--upload-pack=evil`, empty) — do the same (branch names starting with `-`).

### 7c. Workspace / project root
- `ctx.project()` → `Option<Project>`; `host::invoking_project()` (1.18); `host::projects()`; `project.root()` → abs path. All reads need `project.read`.
- Repo root may differ from project root: use `vcs_roots()` / `vcs_repository_at()` and pass `git -C <root>` (UNVERIFIED that IDE allows/regards `-C` specially; it's just an arg, cwd is always project root).

### 7d. Capability model (relevant)
| Capability | Risk | Use |
|---|---|---|
| `project.read` | Low | `root()`, `projects()` |
| `vcs.read` | Low | status/remotes/roots, git menu context |
| `vcs.write` | Medium | `vcs_fetch()` (prune) |
| `storage` | Low | `host::storage` |
| `events` | Low | `vcs-changed`, `settings-changed` |
| `process:git` | **High** | everything branch-related |
| (none) | — | logging, notifications, status bar, tasks, prompts, views, dialogs |

```toml
[capabilities]
required = ["project.read", "vcs.read", "process:git"]
optional = ["vcs.write", "storage", "events"]

[capabilities.reasons]   # API 1.19
"process:git" = "Lists, classifies and deletes local branches with git."
```
Missing cap → `Error::Denied("<cap>")`; `host::open_permissions()` (1.19) opens the plugin's permissions page. Processes, `vcs_fetch`, newer Git reads require **trusted project**.

---

## 8. Notifications, confirmation, progress

```rust
host::notify(NotificationLevel::Info, "Title", "Body");                       // Info | Warning | Error
host::notify_with_actions(level, title, body, &[NotificationAction::new("Retry", "check").argument("again")])?;  // ≤3 buttons, run declared commands
project.notify(level, title, body, &actions)?;                                // 1.5, project's window, also from background
host::confirm("Delete 3 branches?", "feature/a, feature/b, …")?;              // bool
let task = host::begin_task("Deleting branches", true);                      // shown with background tasks
task.report(i, Some(total), Some("feature/a"));
if task.is_cancelled() { /* stop */ }
// drop(task) ends it
host::output_append("Branch Cleaner", text)?; host::output_reveal("Branch Cleaner")?;   // 1.4 Output tab
host::log(LogLevel::Info, "msg");                                              // IDE log
```
Lifecycle doc snippet:
```rust
let task = host::begin_task("Scanning files", true);
for (i, file) in files.iter().enumerate() {
    if task.is_cancelled() { break; }
    task.report(i as u32, Some(files.len() as u32), None);
}
```
Auto-refresh on repo change: `host::subscribe(EventKind::VcsChanged)` in `activate`, or `activation = ["on-event:vcs-changed"]` (cap `events`). Timers: `host::schedule(id, after_ms)` (1.21).

---

## 9. Settings & storage

### Settings (generated page under Settings › Plugins, project overrides global)
```toml
[contributes.settings]
schema = "settings.schema.json"
```
```json
{
  "properties": {
    "context": { "type": "string", "title": "Context", "default": "" },
    "tailLines": { "type": "integer", "title": "Log lines", "default": 200 },
    "shell": { "type": "string", "enum": ["sh", "bash"], "default": "sh" }
  }
}
```
- Types `boolean`, `string` (`enum`, `multiline`), `number`, `integer` with `default`.
- API 1.3: `[[contributes.settings.pages]]` (`id`, `title`, `schema`), `"group"`, **string arrays** (`"type":"array","items":{"type":"string"}` → add/remove/reorder; ≤1000 entries), object tables, page actions (`[[contributes.settings.pages.actions]] title, command`). Requires `^1.3` "when using pages, groups, arrays or actions".
- API 1.21: `presentation` (`select|radio|segmented|slider|color|checkbox-list`), `enumOptions`, `minimum/maximum/step`, `when`.
- Read: `host::setting(key) -> Option<String>` (JSON, incl. arrays), `setting_bool`, `setting_string`, `setting_number`. React: `settings-changed` event (1.4). Open: `host::open_settings(page)` (1.19).
- Protected branches → string array setting e.g. `protectedBranches` default `["main","master","develop"]`; stale days → `integer`.

### Storage
| | idle reclaim | restart/update | uninstall |
|---|---|---|---|
| `self` memory | lost | lost | — |
| `host::storage::{get,set,delete,keys}` (cap `storage`, 64 MiB) | kept | kept | removed |
| `host::fs::plugin_dir()` (no cap) | kept | kept | removed |

---

## 10. Testing

- **Native `cargo test` against SDK mock host** (`openidea_plugin::mock::MockHost`). On non-wasm targets SDK calls the mock.
```rust
#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn counts_and_shouts() {
        let host = MockHost::install();
        host.open_editor("/project/a.md", "markdown", "one two three", &[(0, 4, 0, 7)]);
        WordTools.run_command("count", &host.invocation(), None).unwrap();
        assert_eq!(host.notifications()[0].body, "3 words");
    }
}
```
MockHost API useful here (from `src/mock.rs`):
- `MockHost::install()`, `.with_capabilities(&["vcs.read", ...])` (others → `Denied`), `.with_git_action_context(GitActionContext{..})`
- `set_project_root(Some("/repo"))`, `set_setting(key, json)`, `set_vcs_status(..)`, `set_vcs_remotes(&[..])`, `set_vcs_repositories(..)`
- `on_process("git", |args: &[String], stdin: Option<&str>| -> Result<ProcessOutput, Error> {..})`, `process_runs() -> Vec<ProcessRun{program,args,env,cwd}>`
- `answer_next_prompt(Some(&["key"]))` / `None` — scripts `pick`/`pick_many`/`input`/`confirm` (confirm: `Some(_)` = OK; unscripted = dismissed)
- Records: `notifications()`, `notifications_with_actions()`, `storage()`, `tasks()`, `refreshed_views()`, `revealed_views()`, `view_messages()`, `logs()`, `subscriptions()`
- `host.invocation()`, `host.context(plugin_id)`
- Git-graph test pattern: `host.on_process("git", |args, _| match args { [...] => ..., other => panic!(...) })`, then call `plugin.handle(VIEW, ViewEvent::Message(json!({"op":"load"}).to_string()), &ctx)` and assert `host.view_messages()`.
- **Pure logic** (parse `git for-each-ref`, classify merged/gone/stale, protected-pattern matching) → plain Rust unit tests.
- Package validation: `openidea-plugin check` (runs after every `build`).
- Manual: `openidea-plugin link` + Reload. Logs: `RUST_LOG=info,ide_plugin=trace`, Help › Show Log in Finder.
- Fixtures with native tests to copy: `crates/ide-plugin/tests/fixtures/{hello,checkstyle,csv-editor}`.

Recommended tooling: Rust stable + `wasm32-wasip2`, `cargo test`, `cargo clippy`, `serde_json`. TypeScript/vitest only if you build a web view page (not documented by OpenIDEA; page is plain static files).

---

## 11. Closest samples

| Sample | Path | Why |
|---|---|---|
| **Git Graph** (3rd party) | `github.com/gimso2x/openidea-git-graph` (`plugin.toml`, `src/lib.rs`, `web/app.js`) | `process:git` + `events` + bottom web tool window; branch create/rename/**delete (`git branch -d/-D`)**, `VcsChanged` auto-refresh, MockHost tests with `on_process("git")`; SDK tag `v0.1.56`, `engines.openidea = "^1.19"` |
| Git Submodules (3rd party) | `github.com/sdwchuang/openidea-plugin-git-submodules` | `vcs.read` + optional `process:git` with `[capabilities.reasons]`, status bar, `on-event:vcs-changed`, settings |
| `jobs` fixture | `crates/ide-plugin/tests/fixtures/jobs` | `process:<prog>` + tool window tree + settings + notification actions + pick |
| `checkstyle` fixture | `crates/ide-plugin/tests/fixtures/checkstyle` | `process:` + storage + native tests |
| `hello` fixture | `crates/ide-plugin/tests/fixtures/hello` | commands, menu, keymap, status bar, tree view |
| `tables` fixture | `crates/ide-plugin/tests/fixtures/tables` | sortable table + `viewItem.context` |
| `settings-pages`, `settings-controls` fixtures | `crates/ide-plugin/tests/fixtures/` | multi-page settings, arrays, actions, 1.21 controls |
| `api21_git_actions.rs` | `sdk/rust/openidea-plugin/tests/` | git menu context tests |

---

## 12. Suggested shape (derived, not prescribed by docs)

- `engines.openidea = "^1.21"` if using `git.branch.context`/`git.branches.popup` menus or 1.21 settings controls; else `^1.3` (settings arrays) / `^1.4` (Output).
- Caps: required `project.read`, `vcs.read`, `process:git`; optional `vcs.write` (fetch --prune via `vcs_fetch`), `storage`, `events`.
- Commands: `open`, `refresh`, `delete-selected`, `fetch-prune`; menus `tools` + `git.branches.popup`.
- View `branches` (`location = "bottom"`), declarative Form-with-checkboxes or web page.
- Git calls: `for-each-ref --format=... refs/heads`, `branch --merged <base>`, upstream `[gone]` via `%(upstream:track)`, committer date for stale; delete via `branch -d` (merged) / `-D` (forced, extra confirm).

---

## UNVERIFIED / not found in sources

- UNVERIFIED: any JS/TS plugin SDK or typings for `window.openidea` (none found; only Rust SDK; web bridge defined in IDE `src/features/plugins/views/frame.ts`).
- UNVERIFIED: any built-in branch list/delete/merged API — confirmed absent in WIT `vcs` interface (must use `process:git`).
- UNVERIFIED: a VCS/Git **main menu** contribution id (only `tools`, `git.branches.popup`, `git.branch.context` documented).
- UNVERIFIED: checkbox column in `Body::Table` (Table cells are `Vec<Vec<String>>`; none documented).
- UNVERIFIED: pre-selected items in `pick_many` (`PickItem` has only `key,label,description`).
- UNVERIFIED: whether `pick`/`confirm` work inside `Views::handle` for web-view `Message` events (WIT says "Works in a command/event of a window"; README table says "From a command/event…"; `clipboard.read` doc lists "web view messages" as unattended — implies prompts from web messages may be `invalid`). Test early; fallback: confirm UI inside the web page, or run a declared command via `host::execute_command("plugin.<id>.<cmd>", arg)` (own commands need no cap).
- UNVERIFIED: string-array settings with single `schema` form (docs: arrays require `^1.3`, described under pages section).
- UNVERIFIED: `[[contributes.settings]]` (array form used by git-submodules) vs documented `[contributes.settings]` table — use documented table form.
- UNVERIFIED: E2E/integration harness for third-party plugins in a running IDE (only native mock tests + `openidea-plugin check`; host integration tests are for IDE contributors).
- UNVERIFIED: behaviour of `git -C <path>` for repos whose root ≠ project root (process cwd is always project root).
- UNVERIFIED: tag `v0.1.59` SDK exact API set beyond docs (SDK `API_VERSION` on main = "1.22"; WIT on main = 1.23.0).
- Note: docs dir mentions example "Git Toolbox" plugin (degrades without `vcs.write`) — no source found.
