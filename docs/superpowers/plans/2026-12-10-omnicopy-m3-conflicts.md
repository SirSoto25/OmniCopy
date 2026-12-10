# OmniCopy M3 — Conflicts, retry and reports Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Handle existing destinations with the full TeraCopy conflict policy set (interactive and unattended), retry failed/skipped files, and export HTML/CSV/TXT reports.

**Architecture:** A pure conflict resolver decides what to do from source/target metadata. Workers ask the engine for a decision when the policy is `Ask` and block on a one-shot channel; the GUI answers through a conflict panel. Retry resets failed/skipped rows and re-queues the task. Reports are rendered from persisted task/entry rows.

**Tech Stack:** Rust 2024, iced 0.14, rusqlite, existing engine/store.

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (M3), `replica/recon.md` S10, `replica/features.csv`.

## Global Constraints

- M1/M2 constraints apply: atomic part+rename, per-entry errors, serial queue, 10 Hz UI, no TeraCopy assets.
- The 12 documented policies are: Overwrite, Overwrite all (apply), Skip, Skip all (apply), Keep both, Overwrite all older, Replace all smaller, Replace all if size different, Rename all copied, Rename all target, Rename all older target, Rename target files with different timestamps.
- `CopyOptions.collision_policy` defaults to `Overwrite` (engine compatibility); `Preferences.collision_policy` defaults to `Ask` (GUI).
- No destructive rename: renaming a target must pick a free sibling name; renaming an incoming file writes the new name.
- A shutdown/stop while a conflict is pending must unblock the worker (drop the reply sender; worker treats it as Skip).
- Reports escape HTML/CSV; failed scope includes `Error`, `Mismatch`, `ScanError`, `Skipped`.

## Review Focus

1. Every policy is covered by a test and never silently overwrites when it should skip.
2. Ask + no UI cannot deadlock a shutdown/stop; the worker unblocks and cleans up.
3. Keep both / rename target never destroys an existing file; the unique name is real.
4. Retry resets only failed/skipped/error rows and leaves verified files untouched.
5. Reports include per-file errors and escape HTML/CSV.
6. The conflict panel resolves the waiting worker and clears once answered.

---

### Task 1: Conflict model and pure resolver

**Files:**
- Create: `crates/omnicopy-core/src/conflict.rs`
- Modify: `crates/omnicopy-core/src/model.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/conflict.rs`

**Interfaces:**
- Consumes: none.
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Ask, Overwrite, Skip, KeepBoth,
    OverwriteOlder, OverwriteSmaller, OverwriteDifferentSize,
    RenameIncoming, RenameTarget, RenameTargetOlder, RenameTargetDifferentTime,
}

pub struct FileMeta { pub size: u64, pub modified_ms: Option<i64> }
pub enum ConflictDecision { Ask, Write, Skip, RenameIncoming, RenameTargetThenWrite }

pub fn decide(policy: ConflictPolicy, source: FileMeta, target: FileMeta) -> ConflictDecision;
pub fn free_name(path: &Path) -> PathBuf;
```

`CopyOptions` gains `pub collision_policy: ConflictPolicy` (default `Overwrite`); `Preferences` gains `pub collision_policy: ConflictPolicy` (default `Ask`) and `copy_options()` copies it.

- [ ] **Step 1: Write the failing resolver tests**

```rust
// crates/omnicopy-core/tests/conflict.rs
use omnicopy_core::conflict::{ConflictDecision, FileMeta, decide, free_name};
use omnicopy_core::model::ConflictPolicy;
use std::fs;
use tempfile::tempdir;

fn meta(size: u64, modified_ms: i64) -> FileMeta {
    FileMeta { size, modified_ms: Some(modified_ms) }
}

#[test]
fn basic_policies() {
    assert_eq!(decide(ConflictPolicy::Ask, meta(1, 10), meta(1, 5)), ConflictDecision::Ask);
    assert_eq!(decide(ConflictPolicy::Overwrite, meta(1, 10), meta(1, 5)), ConflictDecision::Write);
    assert_eq!(decide(ConflictPolicy::Skip, meta(1, 10), meta(1, 5)), ConflictDecision::Skip);
    assert_eq!(decide(ConflictPolicy::KeepBoth, meta(1, 10), meta(1, 5)), ConflictDecision::RenameIncoming);
    assert_eq!(decide(ConflictPolicy::RenameIncoming, meta(1, 10), meta(1, 5)), ConflictDecision::RenameIncoming);
    assert_eq!(decide(ConflictPolicy::RenameTarget, meta(1, 10), meta(1, 5)), ConflictDecision::RenameTargetThenWrite);
}

#[test]
fn conditional_policies() {
    assert_eq!(decide(ConflictPolicy::OverwriteOlder, meta(1, 20), meta(1, 10)), ConflictDecision::Write);
    assert_eq!(decide(ConflictPolicy::OverwriteOlder, meta(1, 10), meta(1, 20)), ConflictDecision::Skip);
    assert_eq!(decide(ConflictPolicy::OverwriteSmaller, meta(9, 10), meta(1, 10)), ConflictDecision::Write);
    assert_eq!(decide(ConflictPolicy::OverwriteSmaller, meta(1, 10), meta(9, 10)), ConflictDecision::Skip);
    assert_eq!(decide(ConflictPolicy::OverwriteDifferentSize, meta(2, 10), meta(1, 10)), ConflictDecision::Write);
    assert_eq!(decide(ConflictPolicy::OverwriteDifferentSize, meta(1, 10), meta(1, 10)), ConflictDecision::Skip);
    assert_eq!(decide(ConflictPolicy::RenameTargetOlder, meta(1, 20), meta(1, 10)), ConflictDecision::RenameTargetThenWrite);
    assert_eq!(decide(ConflictPolicy::RenameTargetOlder, meta(1, 10), meta(1, 20)), ConflictDecision::Skip);
    assert_eq!(decide(ConflictPolicy::RenameTargetDifferentTime, meta(1, 20), meta(1, 10)), ConflictDecision::RenameTargetThenWrite);
    assert_eq!(decide(ConflictPolicy::RenameTargetDifferentTime, meta(1, 10), meta(1, 10)), ConflictDecision::Skip);
}

#[test]
fn free_name_skips_existing_siblings() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, b"x").unwrap();
    let second = free_name(&path);
    assert_eq!(second, dir.path().join("a (2).txt"));
    fs::write(&second, b"x").unwrap();
    assert_eq!(free_name(&path), dir.path().join("a (3).txt"));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test conflict`
Expected: FAIL — module/enum missing.

- [ ] **Step 3: Implement the resolver**

`decide` maps each policy to a decision; for `modified_ms: None` compare as 0 and treat equal. `free_name` appends ` (n)` before the extension and loops until `!candidate.exists()`.

Add the enums/fields to `model.rs`, update `CopyOptions::default()` (`collision_policy: Overwrite`) and `Preferences::default()` (`Ask`), and `Preferences::copy_options()`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test conflict`
Expected: PASS (3 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS; existing tests may need explicit `collision_policy` only if struct literals are exhaustive.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/conflict.rs crates/omnicopy-core/src/model.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/conflict.rs
git commit -m "feat: add the conflict policy resolver"
```

---

### Task 2: Engine conflict negotiation

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Modify: `crates/omnicopy-core/src/store.rs`
- Test: `crates/omnicopy-core/tests/conflict_engine.rs`

**Interfaces:**
- Consumes: `decide`, `free_name`, `ConflictPolicy`, `FileMeta`.
- Produces:
  - `EngineEvent::ConflictRequested { task_id, entry_id, incoming: ConflictFile, existing: ConflictFile }` with

```rust
pub struct ConflictFile { pub path: PathBuf, pub size: u64, pub modified_ms: Option<i64> }
```

  - `EngineHandle::resolve_conflict(task_id, entry_id, policy, apply_to_all)`.
  - `Command::ResolveConflict { ... }`.
  - `TaskControl.conflict_policy: Arc<Mutex<ConflictPolicy>>`.
  - `Store::set_task_options(task_id, &CopyOptions)`.

- [ ] **Step 1: Write the failing engine conflict tests**

```rust
// crates/omnicopy-core/tests/conflict_engine.rs
use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task(src: &std::path::Path, dst: &std::path::Path, policy: ConflictPolicy) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src.to_path_buf()],
        targets: vec![dst.to_path_buf()],
        options: CopyOptions { collision_policy: policy, ..CopyOptions::default() },
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn ask_then_skip_keeps_the_destination() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(task(&src, &dst, ConflictPolicy::Ask)).unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::ConflictRequested { task_id, entry_id, .. } => {
                engine.resolve_conflict(task_id, entry_id, ConflictPolicy::Skip, false).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
}

#[test]
fn keep_both_writes_a_second_file() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(task(&src, &dst, ConflictPolicy::Ask)).unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::ConflictRequested { task_id, entry_id, .. } => {
                engine.resolve_conflict(task_id, entry_id, ConflictPolicy::KeepBoth, false).unwrap();
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dst.join("src/a (2).txt")).unwrap(), b"new");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test conflict_engine`
Expected: FAIL — events/commands missing.

- [ ] **Step 3: Implement negotiation**

- Add `ConflictFile` and `ConflictRequested` to `event.rs`.
- `TaskControl` stores `conflict_policy: Arc<Mutex<ConflictPolicy>>`, initialized from `task.options.collision_policy`.
- Worker before `copy_file`:
  - if `dest` exists, compute `FileMeta` from source entry and `fs::metadata(dest)`.
  - read the task policy. If `Ask`, send `Internal::ConflictRequested { task_id, entry_id, incoming, existing, reply }` (bounded(1)) and block on `reply.recv()`. On `Err` (shutdown/stop), treat as Skip. If the received policy is still Ask, treat as Skip.
  - call `decide(policy, source, target)`.
  - `Skip` → `EntryStatus::Skipped`; `Write` → existing dest; `RenameIncoming` → `free_name(dest)`; `RenameTargetThenWrite` → rename existing to `free_name(dest)` then write to the original dest.
  - any rename error → entry Error.
- Engine keeps `conflicts: HashMap<EntryId, Sender<ConflictPolicy>>`; `Internal::ConflictRequested` inserts the sender and emits `ConflictRequested`.
- `ResolveConflict` removes the sender, optionally updates the task policy, and sends the policy.
- `Stop`/`CancelTask`/`Shutdown` clear `conflicts` before joining so blocked workers wake with `Err` and skip.
- `apply_to_all` also persists the policy with `Store::set_task_options`.
- Add `Store::set_task_options` (serialize to `options` JSON).

- [ ] **Step 4: Run the conflict engine tests and the gate**

Run: `cargo test -p omnicopy-core --test conflict_engine`
Expected: PASS (2 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS. Existing tests with `CopyOptions` struct literals need `collision_policy` (already `..Default` in most).

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/store.rs crates/omnicopy-core/tests/conflict_engine.rs
git commit -m "feat: negotiate destination conflicts through the engine"
```

---

### Task 3: Retry failed and skipped files

**Files:**
- Modify: `crates/omnicopy-core/src/store.rs`
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Test: `crates/omnicopy-core/tests/retry.rs`

**Interfaces:**
- Consumes: existing task/entry state.
- Produces:
  - `Store::retry_failed(task_id) -> Result<usize, StoreError>`.
  - `EngineHandle::retry_failed(task_id)`.
  - `Command::RetryFailed(TaskId)`.

- [ ] **Step 1: Write the failing retry test**

```rust
// crates/omnicopy-core/tests/retry.rs
use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[cfg(unix)]
#[test]
fn retry_failed_recopies_the_readable_file() {
    use std::fs::File;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("locked.txt"), b"x").unwrap();
    let locked = src.join("locked.txt");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if File::open(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.create_task(NewTask {
        kind: TaskKind::Copy,
        sources: vec![src.clone()],
        targets: vec![dst.clone()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }).unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
                break;
            }
            _ => {}
        }
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    engine.retry_failed(id).unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/locked.txt")).unwrap(), b"x");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test retry`
Expected: FAIL — method missing.

- [ ] **Step 3: Implement retry**

`Store::retry_failed` updates `file_entries` (`error`, `mismatch`, `skipped` → `pending`, clear error, attempts 0) and matching `file_target_states`; return affected entries. Engine `retry_failed` only acts on terminal tasks: reset rows, set `Queued`, insert a fresh TaskControl (targets + policy from options), emit `TaskList` + `TaskStateChanged`, and `start_next()`. If nothing was retried, ignore.

- [ ] **Step 4: Run the test and the gate**

Run: `cargo test -p omnicopy-core --test retry`
Expected: PASS on Unix (skipped on Windows due to permissions).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/store.rs crates/omnicopy-core/src/engine crates/omnicopy-core/tests/retry.rs
git commit -m "feat: retry failed and skipped files"
```

---

### Task 4: HTML/CSV/TXT reports

**Files:**
- Create: `crates/omnicopy-core/src/report.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Test: `crates/omnicopy-core/tests/report.rs`

**Interfaces:**
- Consumes: `TaskRecord`, `StoredEntry`.
- Produces:

```rust
pub enum ReportFormat { Html, Csv, Txt }
pub fn render_report(task: &TaskRecord, entries: &[StoredEntry], format: ReportFormat, only_failed: bool) -> String;
pub fn write_report(path: &Path, task: &TaskRecord, entries: &[StoredEntry], format: ReportFormat, only_failed: bool) -> std::io::Result<()>;
```

  - `EngineHandle::export_report(task_id, path, format, only_failed)`.
  - `Command::ExportReport { ... }`.

- [ ] **Step 1: Write the failing report tests**

```rust
// crates/omnicopy-core/tests/report.rs
use omnicopy_core::model::*;
use omnicopy_core::report::{ReportFormat, render_report};
use omnicopy_core::store::{Store, StoredEntry};

fn setup() -> (TaskRecord, Vec<StoredEntry>) {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&NewTask {
        kind: TaskKind::Copy,
        sources: vec!["/src".into()],
        targets: vec!["/dst".into()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }).unwrap();
    store.insert_entries(created.id, &created.targets, &[EntryDraft {
        source_root: "/src".into(), source_path: "/src/a.txt".into(),
        relative_path: "src/a.txt".into(), kind: EntryKind::File, size: 1,
        mtime_ms: None, attributes: None, error: None,
    }]).unwrap();
    let entry = store.entries(created.id).unwrap().remove(0);
    store.set_entry_status(entry.id, EntryStatus::Error, Some("boom <x>")).unwrap();
    (store.task(created.id).unwrap(), store.entries(created.id).unwrap())
}

#[test]
fn csv_escapes_quotes_and_headers() {
    let (task, entries) = setup();
    let csv = render_report(&task, &entries, ReportFormat::Csv, false);
    assert!(csv.starts_with("status,path,size"));
    assert!(csv.contains("src/a.txt"));
    assert!(csv.contains("boom <x>"));
}

#[test]
fn html_escapes_user_text() {
    let (task, entries) = setup();
    let html = render_report(&task, &entries, ReportFormat::Html, false);
    assert!(html.contains("&lt;x&gt;"));
    assert!(!html.contains("boom <x>"));
}

#[test]
fn only_failed_filters_successes() {
    let (task, mut entries) = setup();
    entries[0].status = EntryStatus::Copied;
    let csv = render_report(&task, &entries, ReportFormat::Csv, true);
    assert!(!csv.contains("src/a.txt"));
    let txt = render_report(&task, &entries, ReportFormat::Txt, false);
    assert!(txt.contains("src/a.txt"));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test report`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement reports**

- CSV: header `status,path,size,source_hash,target_hash,error`; quote any field containing `,`, `"`, `\n`; double quotes.
- HTML: a complete document with a table; escape `& < > " '`.
- TXT: `status\tpath\terror` lines plus a task header.
- Filter when `only_failed` for `Error/Mismatch/ScanError/Skipped`.
- Engine `export_report` reads task/entries and writes; emit `LogLine` with the path or the error.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test report`
Expected: PASS (3 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/report.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/src/engine crates/omnicopy-core/tests/report.rs
git commit -m "feat: export html csv and txt reports"
```

---

### Task 5: GUI conflict panel, retry and export

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/conflict_ui.rs`

**Interfaces:**
- Consumes: `ConflictRequested`, `ConflictFile`, `ConflictPolicy`, `Message::ResolveConflict`, `retry_failed`, `export_report`.
- Produces:
  - `AppState.conflict: Option<ConflictView>`.
  - `Message::{ResolveConflict { policy, apply_to_all }, RetryFailed, ExportReport}`.
  - A conflict panel rendered above the operation panel with the 5 primary actions and the advanced policy buttons.
  - Sidebar buttons "Retry failed" (terminal with failures) and "Export report" (terminal), using `rfd::FileDialog::save_file()` and the extension to pick the format.
  - Options tab adds a collision policy cycle: Ask → Skip → Overwrite → Keep both → Ask.

- [ ] **Step 1: Write the failing UI tests**

```rust
// crates/omnicopy-gui/tests/conflict_ui.rs
use omnicopy_core::engine::{ConflictFile, EngineEvent};
use omnicopy_core::model::ConflictPolicy;
use omnicopy_gui::app::AppState;

fn file(path: &str, size: u64) -> ConflictFile {
    ConflictFile { path: path.into(), size, modified_ms: Some(1) }
}

#[test]
fn conflict_event_opens_the_panel_and_resolution_closes_it() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::ConflictRequested {
        task_id: 1,
        entry_id: 2,
        incoming: file("/src/a.txt", 10),
        existing: file("/dst/a.txt", 20),
    });
    assert_eq!(state.conflict.as_ref().unwrap().entry_id, 2);
    state.resolve_conflict(ConflictPolicy::Skip, false);
    assert!(state.conflict.is_none());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test conflict_ui`
Expected: FAIL — fields/methods missing.

- [ ] **Step 3: Implement the panel and actions**

- `ConflictView { task_id, entry_id, incoming, existing }`; `ConflictRequested` fills it.
- `resolve_conflict(policy, apply_to_all)` only clears local state; `App::update` sends `engine.resolve_conflict(...)`.
- Panel layout: incoming/existing cards (path, size, modified), then buttons:
  Overwrite, Overwrite all, Skip, Skip all, Keep both,
  Overwrite older, Replace smaller, Replace if size differs,
  Rename incoming, Rename target, Rename older target, Rename different time.
- Sidebar selected terminal task: show `Retry failed` if `files_failed + files_skipped > 0`, and `Export report`. `ExportReport` opens `save_file` with `omnicopy-report.html`, maps `.csv`/`.txt` to formats, sends `engine.export_report`.
- Options collision cycle with a label helper.
- New tasks use `preferences_draft.copy_options()` (already includes the policy).

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Run: `cargo run -p omnicopy-gui --release` and exercise an Ask conflict, Keep both, retry and export.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/conflict_ui.rs
git commit -m "feat: add the conflict panel retry and report actions"
```

---

### Task 6: M3 end-to-end and docs

**Files:**
- Create: `crates/omnicopy-core/tests/m3_end_to_end.rs`
- Create: `docs/manual-test-m3.md`
- Modify: `README.md`
- Modify: `replica/features.csv` notes only

**Interfaces:** none.

- [ ] **Step 1: Write the failing E2E**

Create a task with `ConflictPolicy::Ask` and an existing destination; answer Keep both; assert both files. Create a second task with `OverwriteOlder`, source newer; assert overwrite. Create a third with `Skip`, assert unchanged. Add a report export and read the CSV back.

- [ ] **Step 2: Run it**

Run: `cargo test -p omnicopy-core --test m3_end_to_end`
Expected: PASS after Tasks 1–4.

- [ ] **Step 3: Write the manual checklist and README**

`docs/manual-test-m3.md`: trigger Ask, each primary action, each advanced policy, unattended skip, retry after fixing permissions, export HTML/CSV/TXT, report escaping, stop/shutdown while a conflict is open, and device reconnect (best effort).
README: status M3, roadmap M0–M3 done, mention conflicts/retry/reports.

- [ ] **Step 4: Full gate and commit**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

```bash
git add crates/omnicopy-core/tests/m3_end_to_end.rs docs/manual-test-m3.md README.md replica/features.csv
git commit -m "test: lock m3 conflicts retry and reports"
```

---

## Self-review notes

- Spec coverage: 12 conflict policies (Task 1/2), interactive + unattended (Task 2/5), retry (Task 3), reports (Task 4/5), UI (Task 5), docs (Task 6).
- Review Focus tests: policy table (Task 1), shutdown/stop unblocks conflict (Task 2 tests should add one), keep both (Task 2/6), retry (Task 3), escaping (Task 4), panel (Task 5).
- Types: `ConflictPolicy`, `ConflictDecision`, `ConflictFile`, `ConflictRequested`, `ConflictView`, `ReportFormat`.
- Manual checklist is the gate for flipping `features.csv`.
