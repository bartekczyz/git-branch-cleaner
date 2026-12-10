# gitcleaner: functional spec (port reference)

Source: https://github.com/polivkadev/gitcleaner, HEAD `5666b503` (2020-12-28, "Merge pull request #15"). Shallow clone, read-only. No tags.
Purpose: describe exactly what the plugin does so it can be re-implemented as an OpenIDEA plugin. No port code here.

Legend: **[repo]** = behavior in this repo's code. **[platform]** = behavior inherited from IntelliJ's bundled Git plugin (git4idea) APIs the plugin calls. Those parts are not in the repo, depend on the IDE version, and are described from knowledge of git4idea ~2020.x. Check them before relying on them.

---

## 1. What it is

| Item | Value |
|---|---|
| Name | "Git Branch Cleaner" (plugin.xml `<name>`; README title "Git Cleaner") |
| Plugin id | `com.ppolivka.plugin.gitcleaner` |
| Version | 1.1.4 |
| Platform | JetBrains IntelliJ Platform. `since-build="201"` (2020.1), no until-build (`updateSinceUntilBuild false`) |
| Depends | `com.intellij.modules.platform`, `com.intellij.modules.vcs`, `Git4Idea` |
| Language | Java 8 (source/target 1.8), Swing UI with an IntelliJ GUI Designer `.form` file |
| Build | Gradle 6.2.1, `org.jetbrains.intellij` gradle plugin 0.4.16 |
| Size | 8 Java files and 1 `.form` file, about 420 LOC |
| Author | Pavel Polivka (vendor url ppolivka.com) |
| License | Apache License 2.0, file `LICENCE` (British spelling), "Copyright 2017 Pavel Polivka" |
| Tests | **None.** No `src/test`, no test deps |
| i18n | **None.** All strings are hard-coded English. No `.properties` bundles |
| Settings / persisted state | **None.** |

### License notes for a port (Apache-2.0)
- If you copy or adapt code (a derivative work): include a copy of the Apache-2.0 license, keep the copyright notice ("Copyright 2017 Pavel Polivka"), and mark modified files with a "changed" notice (§4a–c).
- The repo has no `NOTICE` file, so §4d (redistribute NOTICE) does not apply.
- §6: the license grants no trademark rights. Do not market the port under the original name or author in a way that implies endorsement. "Inspired by / based on gitcleaner by Pavel Polivka (Apache-2.0)" is fine.
- A clean-room reimplementation from this spec has no copying obligations. A credit line is still good practice.
- Apache-2.0 is compatible with most permissive licenses and with GPLv3, but not with GPLv2-only.

---

## 2. Feature summary

The plugin offers one action. It opens a modal dialog listing **local branches that have no tracked upstream branch**, excluding the current branch. Each row has a checkbox. A branch is **pre-checked if it is fully merged into HEAD** and unchecked otherwise. "Delete selected" deletes the checked branches in a background task, using the IDE's standard Git branch-delete flow. That flow does a safe `-d` delete and, if a branch is not fully merged, offers a force delete.

What it does **not** have (relevant when scoping the port):
- No remote branch deletion. No `git push --delete`.
- No stale/age detection and no day threshold.
- No `git fetch` / `--prune`. It uses whatever remote-tracking refs exist locally.
- No protected-branch list. `main`, `master`, `develop` and others get no special treatment.
- No settings page, no persisted state, no shortcuts, no tool window, and no notifications of its own.
- No multi-repo batch. It works on one repository per invocation.
- No filter or search box, no columns, no sorting.

---

## 3. User-facing surface

### 3.1 Action [repo: plugin.xml]
```xml
<action id="CleanupBranches" class="com.ppolivka.plugin.gitcleaner.BranchCleanerAction"
        text="_Delete Old Branches..." description="Removes unused branches">
    <add-to-group group-id="Git.MainMenu"/>     <!-- main menu Git / VCS > Git -->
    <add-to-group group-id="Git.Menu"/>         <!-- VCS > Git submenu -->
    <add-to-group group-id="Git.ContextMenu"/>  <!-- editor/project-view right-click > Git -->
</action>
```
- Menu text: `Delete Old Branches...`, with mnemonic **D** (the `_`).
- Tooltip/description: `Removes unused branches`.
- README path: "VCS > Git > Delete Old Branches".
- **No keyboard shortcut** is registered.
- **No `update()` override**, so the action is always visible and enabled, even in projects without Git. The checks happen only after the user invokes it.
- Context captured: `event.getProject()` and `CommonDataKeys.VIRTUAL_FILE`, the file the context menu was opened on or the selected file. The file is used to choose the repository.

### 3.2 Invocation flow [repo]
1. **Git executable check** (`GitUtil.testGitExecutable`). The plugin gets the configured git path and identifies its version.
   - Exception while identifying the version → error dialog, title `Cannot Find Git`, message `Cannot find git executable.` → abort.
   - `!version.isSupported()` (IDE's minimum git version) → error dialog, title `Cannot Find Git`, message `Your version of git is not supported.` → abort.
2. **Load branch info** in a **modal, cancellable progress** dialog titled `Loading branch info...` (see §5).
   - No repository found → error dialog, title `Cannot List Branches`, message `Can't find git repository`. The plugin then **throws `RuntimeException("Cannot find git repository")`**. `WorkerUtil` rethrows it on the calling (EDT) thread, so the IDE shows its internal error / exception reporter. This is a bug. The port should abort cleanly instead.
3. Show the **Branches To Delete** dialog (§3.3) via `git4idea.DialogManager.show`.
4. **OK** → start background deletion (§4.5) and close the dialog. **Cancel** → nothing happens.

### 3.3 Dialog "Branches To Delete" [repo: BranchCleanerDialog.java + .form]
`DialogWrapper` (modal, parented to the project frame).

| Property | Value |
|---|---|
| Title | `Branches To Delete` |
| OK button | `Delete selected` |
| Cancel button | platform default (`Cancel`) |
| Size hints | `setHorizontalStretch(2f)`, `setVerticalStretch(1f)`. The form design size is 610×400 |

Layout: one column, grid of 3 rows.
1. Row 0: **JLabel**, left-anchored, exact text:
   `Local branches without tracked branch (unchecked ones are not fully merged to HEAD):`
2. Row 1: **JScrollPane** containing a **JList<CheckboxListItem>** that grows in both directions. One row per branch. Each row is rendered as a `JCheckBox` whose text is the branch short name (e.g. `feature/foo`).
3. Row 2: **JButton**, left-anchored. Its text toggles between `Select all` and `Select none`.

There are no columns and no extra info such as dates, authors or ahead/behind counts. Items appear in the order the IDE's branch collection returns them. Ordering is not guaranteed and the plugin does not sort, so the port should sort alphabetically.

#### Checkbox semantics
- Initial checked state: `checked = !unmergedBranches.contains(name)`, i.e. **checked if merged into HEAD**.
- **Mouse click anywhere on a row toggles its checkbox** (handled in `mouseClicked`). There is **no keyboard toggle**: Space does nothing and the list has no key listener.
- Swing quirk: `locationToIndex` returns the *nearest* row, so clicking empty space below the last row toggles the last row. The port should not copy this.
- JList selection highlighting is effectively invisible: the renderer ignores `isSelected` and always uses the list background. Selection mode is `MULTIPLE_INTERVAL_SELECTION`, but selection has no meaning. Only the checkbox state matters.
- The renderer copies enabled state, font, background and foreground from the list.

#### Select all / Select none button
```java
buttonSelectAll.addActionListener(l -> {
    boolean all = areAllSelected();                // every item checked?
    model.getItems().forEach(i -> i.setSelected(!all));
    branchList.repaint();
    updateButtonSelectAllText(all);                // all was true → now none → show "Select all"
});
// label rule everywhere: text = areAllSelected() ? "Select none" : "Select all"
```
- The label is recomputed after every row click and at dialog init.
- Edge case: with an **empty list**, `allMatch` returns true, so the button reads `Select none`. The dialog still opens with an empty list and an enabled OK button. Pressing OK does nothing, because deleting zero branches queues an empty task.

#### OK action
The plugin collects the labels of checked items in list order, calls `worker.deleteBranches(list)`, then closes the dialog. **There is no secondary confirmation** ("Are you sure?"). The dialog itself is the confirmation.

### 3.4 Notifications / messages
- Its own: only the three error dialogs above (`Messages.showErrorDialog`).
- **[platform]** During deletion, `GitBranchUiHandlerImpl` and `GitBranchWorker` produce the IDE's standard messages:
  - Background progress text `Deleting branches...` in the status bar.
  - After each successful delete, a balloon notification like "Deleted branch <name>" with a **Restore** link (re-creates the branch at its old commit). Later IDE versions add more links, such as "View Commits".
  - When a branch is not fully merged, the IDE shows a "Branch <name> is not fully merged" dialog. It lists the unmerged commits and offers **Delete** (force) or **Cancel**.
  - On git failure, an error notification with the git stderr.
  - Exact wording depends on the IDE version.

---

## 4. Core logic (exact)

### 4.1 Repository selection [repo: GitUtil.getGitRepository]
```java
List<GitRepository> repos = manager.getRepositories();
if (repos.size() == 0) return null;
if (repos.size() == 1) return repos.get(0);
if (file != null) { r = manager.getRepositoryForFile(file); if (r != null) return r; }
return manager.getRepositoryForFile(project.getBaseDir());   // may be null
```
Priority: the single repo, then the repo of the context/selected file, then the repo containing the project base dir, otherwise null (error). After selection the plugin calls `gitRepository.update()` **[platform]**. This re-reads the repo state from `.git` on disk: HEAD, refs and config. It does **not** fetch.

### 4.2 Candidate branches ("local branches without tracked branch") [repo]
```java
GitLocalBranch current = repo.getCurrentBranch();          // null if detached HEAD
localBranches = repo.getBranches().getLocalBranches().stream()
    .filter(b -> b.findTrackedBranch(repo) == null)        // no upstream
    .filter(b -> !b.equals(current))                       // exclude current branch
    .map(GitReference::getName)                            // short name, e.g. "feature/x"
    .collect(toList());
```
- **"No tracked branch" [platform semantics]:** `findTrackedBranch` returns the remote-tracking branch from IntelliJ's `GitBranchTrackInfo`. That info is built from `.git/config` (`branch.<name>.remote` + `branch.<name>.merge`). It is null when:
  - (a) no upstream is configured, **or**
  - (b) an upstream is configured but the remote-tracking ref (`refs/remotes/<remote>/<branch>`) does not exist locally. This is the "gone" case, after the remote branch was deleted and the user fetched with prune.

  So the list covers both **local-only branches** and **branches whose upstream is gone**. Branches tracking a *local* branch (`branch.x.remote = .`) also have no remote-tracking branch and are probably listed too. Verify this case.
- The **current branch** is excluded by equality. On **detached HEAD**, `current` is null, so nothing is excluded by this rule.
- **Remote branches are never listed**, and branches with a live upstream are never listed. This is the only mechanism that protects `main`/`master`/`develop`, because those usually track `origin/*`. A **local-only `main`** (or one whose upstream is gone) that is merged into HEAD **is listed and pre-checked**. The port should add a protected-branch rule.
- No staleness or date logic.

Port-equivalent git CLI (one call):
```
git for-each-ref --format='%(refname:short)%00%(upstream)%00%(upstream:track)' refs/heads
```
A branch is a candidate if `upstream` is empty, or if `upstream:track` == `[gone]` (equivalently, the upstream ref does not resolve). Exclude the current branch from `git symbolic-ref -q --short HEAD`. If that command exits 1, HEAD is detached and no branch is excluded.

### 4.3 Merged / unmerged detection [repo: git4idea/commands/GitNotMergedBranches.java]
The class sits in package `git4idea.commands` and extends `GitImpl`. This is a hack to reach the protected `runCommand`.
```java
GitLineHandler h = new GitLineHandler(repo.getProject(), repo.getRoot(), GitCommand.BRANCH);
h.setSilent(false);            // command is shown in the IDE's VCS console/log
h.setStdoutSuppressed(false);
h.addParameters("--no-merged");
return runCommand(h).getOutput();   // stdout lines; result status NOT checked
```
- Effective command: **`git branch --no-merged`**, run in the repo root. It lists local branches whose tip is **not reachable from HEAD**. IntelliJ prepends its standard `-c` config options, such as `core.quotepath=false`.
- Parsing: each stdout line → `String::trim`. The set of unmerged names = those trimmed lines. Membership is tested with `List.contains(shortName)`.
  - `git branch` prefixes lines with two spaces (`  name`), which trim handles. Current branch lines would carry `* `, but the current branch is always merged into HEAD and never appears.
  - **Parsing bug:** a branch checked out in another **worktree** is prefixed with `+ ` in newer git. Trim does not strip `+ `, so that branch fails to match and would be wrongly **pre-checked**. Color codes, if `color.branch=always` were forced, would also break matching.
  - Port should use machine-readable output instead: `git for-each-ref --no-merged=HEAD --format='%(refname:short)' refs/heads`.
- **Error handling:** if the command fails, `getOutput()` is empty or partial, so every candidate is treated as merged and **pre-checked**. This fails open (unsafe). The port should fail closed: abort, or uncheck everything.
- "Merged" means relative to **HEAD (current checkout)**, not to `main` or to an upstream.

### 4.4 Model passed to UI
`localBranches: List<String>` (candidates) plus `unmergedBranches: List<String>`. Row `checked = !unmerged.contains(name)`.

### 4.5 Deletion [repo + platform]
```java
new Task.Backgroundable(project, "Deleting branches...") {
  public void run(ProgressIndicator ind) {
    GitBranchWorker w = new GitBranchWorker(project, git, new GitBranchUiHandlerImpl(project, git, ind));
    for (String branch : branchesToDelete)
        w.deleteBranch(branch, singletonList(gitRepository));   // sequential, one at a time
  }
}.queue();
```
- **[repo]** Branches are deleted sequentially in list order, in one non-modal background task (title `Deleting branches...`). The dialog has already closed. The progress indicator goes to the platform UI handler. The plugin does no per-branch progress text or fraction itself.
- **[platform] `GitBranchWorker.deleteBranch` → `GitDeleteBranchOperation`:**
  1. Runs a safe delete, **`git branch -d <name>`**. `-d` refuses if the branch is not merged into its upstream, or into HEAD when there is no upstream, which is always the case for these branches.
  2. If git reports "not fully merged", the UI handler shows the not-fully-merged dialog with the list of commits. If the user accepts, it runs **`git branch -D <name>`** (force). Otherwise it skips the branch.
  3. On success, it shows the "Deleted branch" notification with **Restore**, which runs `git branch <name> <oldHash>`.
  4. On other git errors, it shows an error notification. This happens per branch, so later branches still run.
  5. The platform refuses to delete the current branch, but the plugin never lists it anyway.
- So **force delete is never automatic**. It always needs a per-branch user confirmation from the platform dialog. This matches the README: "Each deleted branch will also do a check if it's fully merged to current branch."
- **No remote deletion.** Since candidates have no live upstream, there is nothing remote to delete. Newer IDEs' "also delete tracked branch" option does not apply here.
- No refresh of a list afterwards, because the dialog is gone. The IDE's repo state refreshes itself.

---

## 5. Concurrency / progress
| Phase | Mechanism [repo] | Thread | Cancel |
|---|---|---|---|
| Git version check | synchronous | EDT | n/a |
| Load info (repo pick, `update()`, list branches, `git branch --no-merged`) | `ProgressManager.run(new Task.Modal(project, "Loading branch info...", canBeCancelled=true))` via `WorkerUtil.computeValueInModal`. The result and any exception are returned to the caller through `Ref`s. A `Throwable` is rethrown as-is if it is a RuntimeException/Error, otherwise wrapped | pooled thread, modal progress | Cancel button shown, but the task **never checks the indicator**, so cancel only takes effect after git returns. The result is still used |
| Dialog | `DialogWrapper` modal | EDT | Cancel button |
| Delete | `Task.Backgroundable("Deleting branches...").queue()` | background, status-bar progress | platform indicator. The loop does not check cancel between branches |

Threading bug: `showErrorDialog` for "Can't find git repository" is called **inside** the modal background task, not on the EDT. The port should report errors on the UI thread.

---

## 6. Edge cases (observed behavior)
| Case | Behavior |
|---|---|
| Project with no git repos | Error `Can't find git repository` / `Cannot List Branches`, followed by an uncaught RuntimeException (IDE error report) |
| Multiple repos, no file context, base dir not a repo | Same as above |
| git missing or too old | Error dialog `Cannot Find Git` and abort |
| Detached HEAD | No branch is excluded as "current". Merge check is against the detached commit |
| No candidates | Empty dialog, button reads `Select none`, OK does nothing |
| Branch with configured upstream whose remote ref was pruned ("gone") | Listed (see 4.2b) |
| Branch with live upstream (incl. main/master tracking origin) | Not listed |
| Local-only main/master/develop | Listed. Pre-checked if merged into HEAD. **No protection** |
| Unmerged branch that the user checks | `-d` fails, then the platform asks to force delete (`-D`) |
| `git branch --no-merged` fails | Every candidate pre-checked (fail open) |
| Branch checked out in another worktree | Mis-parsed (`+ ` prefix), so pre-checked. Deletion then fails in git (branch in use) |
| Branch names with `/` | Fine (short names used throughout) |
| Clicking below the last row | Toggles the last row (Swing nearest-index quirk) |
| Keyboard-only use | Rows cannot be toggled |

---

## 7. Tests
None. There is no test source set and no CI config. The port should add unit tests at least for:
- candidate filtering (no upstream / gone upstream / current / detached)
- unmerged parsing (prefixes, worktree `+`, empty, failure)
- initial check state
- the Select all/none label rule
- protected-branch matching (new feature)

---

## 8. Portability split

### IntelliJ-specific (re-implement with OpenIDEA equivalents)
- `plugin.xml` action registration into `Git.MainMenu` / `Git.Menu` / `Git.ContextMenu`, and `AnAction` / `AnActionEvent` / `CommonDataKeys.VIRTUAL_FILE`.
- `DialogWrapper`, `git4idea.DialogManager`, the `.form` GUI Designer layout, Swing `JList` + `JCheckBox` renderer, `CollectionListModel`.
- `Messages.showErrorDialog`.
- `ProgressManager` / `Task.Modal` / `Task.Backgroundable` / `ProgressIndicator`.
- `GitExecutableManager` (path and version, `isSupported`).
- `GitRepositoryManager`, `GitRepository.update()`, `getBranches()`, `getCurrentBranch()`, `GitLocalBranch.findTrackedBranch` (tracking-info semantics).
- `GitLineHandler` / `GitImpl.runCommand`. The package-injection hack in `git4idea.commands` should not be ported.
- `GitBranchWorker` + `GitBranchUiHandlerImpl`. These provide the safe delete, the not-fully-merged force-delete dialog, and the Restore notification. **The port must re-create this flow itself** if OpenIDEA has no equivalent.

### Portable core logic (pure, easily unit-tested)
1. Repo selection precedence: single repo → repo of context file → repo of project root → error.
2. Candidate = local branch, AND (no upstream OR upstream gone), AND not current.
3. Unmerged set = `--no-merged HEAD`. Initial checked = not in unmerged set.
4. Select-all toggle and label rule.
5. Delete loop: sequential `git branch -d`. On "not fully merged", ask the user, then `git branch -D`. Report each result. Offer restore via the recorded SHA (`git rev-parse <branch>` before delete).
6. Recommended port fixes:
   - machine-readable git output
   - fail closed on errors
   - sorted list
   - keyboard toggle
   - protected-branch patterns (e.g. `main`, `master`, `develop`, `release/*`), excluded or never pre-checked
   - honor cancellation
   - an optional `git fetch --prune` before listing, so "gone" detection is current
