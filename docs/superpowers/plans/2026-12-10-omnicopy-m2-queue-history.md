# OmniCopy M2 — Queue, history, resume and preferences Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the M1 single-task copy into a sequential queue with persisted history, restart recovery, basic global preferences and a single-instance guard.

**Architecture:** The engine becomes a serial scheduler: one task scans, then copies, then the next queued task starts. The store keeps preferences, queue order and history expiry. The GUI gains a multi-task sidebar, task selection/deletion and an Options tab backed by the same preferences. A lock file prevents two engines from writing the same database.

**Tech Stack:** Rust 2024, iced 0.14, rusqlite 0.43 (bundled), fs2 (lock file), crossbeam-channel, existing M1 crates.

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (M2 row), `replica/architecture.md`, `replica/schema.sql`. Builds on `docs/superpowers/plans/2026-12-10-omnicopy-m1-vertical-slice.md`.

## Global Constraints

- All M1 constraints still apply: edition 2024, MSRV 1.99, no unsafe, atomic part+rename, per-entry errors, 10 Hz UI polling, no TeraCopy assets.
- M2 adds no new screenshots or brand assets.
- One engine per database: the GUI takes an exclusive lock file; a second instance shows a fatal message instead of opening the store.
- Queue order is `created_at, id`; no drag-reorder in M2 (should-have, deferred).
- A task is `Queued → Scanning → Running → Done/Failed/Cancelled`; only one task may be Scanning or Running at a time.
- History retention is `forever` (0) or N days, applied when a task finishes and purged on startup.
- Manual M1 checklist is still pending; M2 does not flip any `features.csv` row to `yes` without a human run.

## Review Focus

1. Queue order survives a restart and no task runs twice: three queued tasks finish in creation order after a reopen.
2. An interrupted `Running` task becomes `Paused`, its `Writing` entries become `Pending`, and resume never recopies a `Copied/Verified` file.
3. Deleting a task or clearing history never deletes an active/queued/paused task.
4. Preferences apply to newly created tasks only; changing them does not mutate a running task.
5. Two engines cannot open the same database; the second exits with a clear message.
6. Cancelling a queued/scanning task marks it `Cancelled`, cleans its token, and lets the next task start.

---

### Task 1: Preferences, queue queries and history retention in the store

**Files:**
- Modify: `crates/omnicopy-core/src/model.rs`
- Modify: `crates/omnicopy-core/src/store.rs`
- Test: `crates/omnicopy-core/tests/store_m2.rs`

**Interfaces:**
- Consumes: existing `Store`, `TaskRecord`, `CopyOptions`, `HashAlgorithm`.
- Produces:

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    pub verify_after_copy: bool,
    pub threads: usize,
    pub algorithm: HashAlgorithm,
    pub history_days: u32, // 0 = forever
}
impl Default for Preferences;
impl Preferences {
    pub fn copy_options(&self) -> CopyOptions;
}

impl Store {
    pub fn preferences(&self) -> Result<Preferences, StoreError>;
    pub fn set_preferences(&mut self, prefs: &Preferences) -> Result<(), StoreError>;
    pub fn set_history_expiry(&mut self, id: TaskId, expires_at: Option<i64>) -> Result<(), StoreError>;
    pub fn purge_history(&mut self, now_ms: i64) -> Result<usize, StoreError>;
    pub fn clear_history(&mut self) -> Result<usize, StoreError>;
    pub fn all_tasks(&self) -> Result<Vec<TaskRecord>, StoreError>;
    pub fn queued_tasks(&self) -> Result<Vec<TaskRecord>, StoreError>;
}
```

`TaskRecord` gains `pub created_at: i64`.

- [ ] **Step 1: Write the failing store tests**

```rust
// crates/omnicopy-core/tests/store_m2.rs
use omnicopy_core::model::*;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use tempfile::tempdir;

fn task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![PathBuf::from("/src")],
        targets: vec![PathBuf::from("/dst")],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn preferences_default_and_round_trip() {
    let mut store = Store::open_in_memory().unwrap();
    let defaults = store.preferences().unwrap();
    assert!(defaults.verify_after_copy);
    assert_eq!(defaults.threads, 4);
    assert_eq!(defaults.algorithm, HashAlgorithm::Sha256);
    assert_eq!(defaults.history_days, 7);

    let custom = Preferences {
        verify_after_copy: false,
        threads: 8,
        algorithm: HashAlgorithm::Blake3,
        history_days: 0,
    };
    store.set_preferences(&custom).unwrap();
    assert_eq!(store.preferences().unwrap(), custom);
}

#[test]
fn purge_history_removes_only_expired_terminal_tasks() {
    let mut store = Store::open_in_memory().unwrap();
    let old = store.create_task(&task()).unwrap().id;
    let active = store.create_task(&task()).unwrap().id;
    store.set_task_state(old, TaskState::Done).unwrap();
    store.set_history_expiry(old, Some(1_000)).unwrap();
    store.set_task_state(active, TaskState::Queued).unwrap();
    store.set_history_expiry(active, Some(1_000)).unwrap();

    assert_eq!(store.purge_history(2_000).unwrap(), 1);
    assert!(store.task(old).is_err());
    assert!(store.task(active).is_ok());
}

#[test]
fn clear_history_keeps_non_terminal_tasks() {
    let mut store = Store::open_in_memory().unwrap();
    let done = store.create_task(&task()).unwrap().id;
    let queued = store.create_task(&task()).unwrap().id;
    store.set_task_state(done, TaskState::Done).unwrap();
    store.set_task_state(queued, TaskState::Queued).unwrap();

    assert_eq!(store.clear_history().unwrap(), 1);
    assert!(store.task(done).is_err());
    assert!(store.task(queued).is_ok());
}

#[test]
fn all_and_queued_tasks_are_ordered_by_creation() {
    let mut store = Store::open_in_memory().unwrap();
    let first = store.create_task(&task()).unwrap().id;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = store.create_task(&task()).unwrap().id;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let third = store.create_task(&task()).unwrap().id;
    store.set_task_state(second, TaskState::Queued).unwrap();
    store.set_task_state(third, TaskState::Queued).unwrap();

    let all: Vec<_> = store.all_tasks().unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(all, vec![third, second, first]);
    let queued: Vec<_> = store.queued_tasks().unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(queued, vec![second, third]);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p omnicopy-core --test store_m2`
Expected: FAIL — `Preferences` and the new store methods do not exist.

- [ ] **Step 3: Implement the model and store methods**

Add `Preferences` to `model.rs` with the defaults above. Store it in the existing `preferences` table as a single JSON row (`key = 'preferences'`). `task()` selects `created_at` and fills `TaskRecord`. `all_tasks` orders by `created_at DESC, id DESC`; `queued_tasks` filters `state = 'queued'` and orders by `created_at ASC, id ASC`. `purge_history` and `clear_history` delete only `state in ('done','failed','cancelled')`; purge also requires `history_expires_at IS NOT NULL AND history_expires_at <= ?1`. Return affected rows.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test store_m2`
Expected: PASS (4 tests).

Run: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/model.rs crates/omnicopy-core/src/store.rs crates/omnicopy-core/tests/store_m2.rs
git commit -m "feat: add preferences queue queries and history retention"
```

---

### Task 2: Serial queue scheduler

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Test: `crates/omnicopy-core/tests/queue.rs`

**Interfaces:**
- Consumes: `Store::queued_tasks`, `TaskState`, `EngineEvent`.
- Produces:
  - Engine fields `scanning: Option<TaskId>` and `active: Option<TaskId>`.
  - `EngineHandle::cancel_task(id)` sends `Command::CancelTask(id)`.
  - `EngineEvent::TaskList { tasks: Vec<TaskSummary> }` with

```rust
#[derive(Debug, Clone)]
pub struct TaskSummary {
    pub id: TaskId,
    pub state: TaskState,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub totals: Totals,
    pub created_at: i64,
}
```

- [ ] **Step 1: Write the failing queue test**

```rust
// crates/omnicopy-core/tests/queue.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn small_task(root: &std::path::Path, name: &str) -> NewTask {
    let src = root.join(format!("src-{name}"));
    let dst = root.join(format!("dst-{name}"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), name.as_bytes()).unwrap();
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn queued_tasks_run_one_at_a_time_in_creation_order() {
    let dir = tempdir().unwrap();
    let engine = spawn(
        Store::open_in_memory().unwrap(),
        Arc::new(SystemPlatform),
    )
    .unwrap();
    let first = engine.create_task(small_task(dir.path(), "one")).unwrap();
    let second = engine.create_task(small_task(dir.path(), "two")).unwrap();
    let third = engine.create_task(small_task(dir.path(), "three")).unwrap();

    let mut finished = Vec::new();
    let mut max_active = 0;
    let mut active: Vec<TaskId> = Vec::new();
    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Scanning | TaskState::Running,
            } => {
                if !active.contains(&task_id) {
                    active.push(task_id);
                }
                max_active = max_active.max(active.len());
            }
            EngineEvent::TaskFinished { task_id, outcome } => {
                assert_eq!(outcome, TaskOutcome::Success);
                finished.push(task_id);
                active.retain(|id| *id != task_id);
                if finished.len() == 3 {
                    break;
                }
            }
            _ => {}
        }
    }
    assert_eq!(max_active, 1);
    assert_eq!(finished, vec![first, second, third]);
}
```

Note: `create_task` must return `TaskId` now. Change `EngineHandle::create_task` to return `Result<TaskId, EngineError>`; the engine inserts the task synchronously? The command channel is async, so it cannot know the id. Options:
- Add a `create_task` that calls `Store` directly? The engine owns the store.
- Use a response channel: `Command::CreateTask { task, reply: Sender<TaskId> }`; `create_task` sends and waits on reply. This blocks the UI briefly (store insert is fast) and gives the id. Implement `EngineHandle::create_task(&self, task) -> Result<TaskId, EngineError>` with `bounded(1)` reply. Engine sends id after insert (or error).
- This is a useful API for GUI too (select new task). Do it.
- `Command::CreateTask { task, reply }` needs `Sender<TaskId>`; EngineError return if reply fails.
- Existing tests calling `.unwrap()` ignore the return; fine.

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p omnicopy-core --test queue`
Expected: FAIL — `create_task` returns `()` and no sequential scheduler.

- [ ] **Step 3: Implement the serial scheduler**

- `create_task` inserts the task as `Queued`, inserts targets, sends the id on the reply channel, emits `TaskCreated { state: Queued }`, emits `TaskList`, then calls `start_next()`.
- `start_next()` returns immediately if `active.is_some()` or `scanning.is_some()`. Otherwise take the first `store.queued_tasks()` and `begin_scan(id)`.
- `begin_scan(id)` sets `Scanning`, emits state, sets `scanning = Some(id)`, spawns the scan thread. The scan token lives in `TaskControl`.
- `handle_scan_done`: if cancelled → `finish_task(Cancelled)`; on error → `finish_task(Failed)`; on success insert entries/totals, set `scanning = None`, set `Running`, emit state, set `active = Some(id)`, spawn the runner (same worker code as M1).
- `start_task(id)`: if `Queued` and idle → `begin_scan`; if `Paused` and idle → spawn the runner; if `Scanning` → `start_requested = true` (kept for compatibility); otherwise ignore.
- `finish_task`: persist history expiry from preferences, remove task state, join runner, clear `active`/`scanning`, emit `TaskList` + `TaskFinished`, then `start_next()`.
- `Command::CancelTask(id)`: if active → `stop_task`; if scanning → cancel token and set `Cancelling`? Reuse `finish_task(Cancelled)` after the scan returns; set `Stopping` and cancel. If `Queued` or `Paused` (no runner) → set `Cancelled`, emit state + `TaskFinished(Cancelled)`, `TaskList`, `start_next`.
- Update M1 tests that assumed manual start: `stop_before_start_keeps_the_task_queued` now needs a blocking first task, and `creates_scans_and_copies_a_tree` no longer needs to call `start` (calling it is harmless). Adjust the test names/assertions in the same commit.

- [ ] **Step 4: Run the queue test and the full suite**

Run: `cargo test -p omnicopy-core --test queue`
Expected: PASS (1 test).

Run: `cargo test --workspace`
Expected: PASS after the M1 test adjustments.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/tests/queue.rs crates/omnicopy-core/tests/engine_control.rs
git commit -m "feat: serialize scans and copies through a task queue"
```

---

### Task 3: Recovery and resume that skips completed files

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Test: `crates/omnicopy-core/tests/resume.rs`

**Interfaces:**
- Consumes: `Store::recoverable_tasks`, `Store::reset_writing`, `Store::purge_history`, `Preferences`.
- Produces:
  - `EngineHandle::recover() -> Result<(), EngineError>`.
  - `Command::Recover`.
  - `EngineEvent::TaskList` (from Task 2) emitted after recovery.
  - `run_entries` skips entries whose status is `Copied`, `Verified`, `Moved` or `Deleted`, counting their bytes/files as already done.

- [ ] **Step 1: Write the failing resume test**

```rust
// crates/omnicopy-core/tests/resume.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn a_copied_entry_is_not_copied_again_on_resume() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(src.join("b.txt"), b"bee").unwrap();
    fs::write(dst.join("a.txt"), b"keep").unwrap();

    let db = dir.path().join("db.sqlite");
    let mut store = Store::open(&db).unwrap();
    let task = store
        .create_task(&NewTask {
            kind: TaskKind::Copy,
            sources: vec![src.clone()],
            targets: vec![dst.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let entries = vec![
        EntryDraft {
            source_root: src.clone(),
            source_path: src.join("a.txt"),
            relative_path: "src/a.txt".into(),
            kind: EntryKind::File,
            size: 3,
            mtime_ms: None,
            attributes: None,
            error: None,
        },
        EntryDraft {
            source_root: src.clone(),
            source_path: src.join("b.txt"),
            relative_path: "src/b.txt".into(),
            kind: EntryKind::File,
            size: 3,
            mtime_ms: None,
            attributes: None,
            error: None,
        },
    ];
    store.insert_entries(task.id, &task.targets, &entries).unwrap();
    let first = store.entries(task.id).unwrap().remove(0);
    store.set_entry_status(first.id, EntryStatus::Copied, None).unwrap();
    store.set_task_totals(task.id, Totals { files: 2, folders: 1, bytes: 6 }).unwrap();
    store.set_task_state(task.id, TaskState::Paused).unwrap();
    drop(store);

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();
    engine.resume(task.id).unwrap();

    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"keep");
    assert_eq!(fs::read(dst.join("src/b.txt")).unwrap(), b"bee");
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p omnicopy-core --test resume`
Expected: FAIL — `recover` does not exist or the copied entry is overwritten.

- [ ] **Step 3: Implement recovery and skip-completed**

`recover()` sends `Command::Recover`. The engine:
1. reads preferences, calls `store.purge_history(now)`.
2. for every `store.recoverable_tasks()`: `reset_writing`; `Scanning` → `Cancelled` with error `"interrupted during scan"`; `Running`/`Stopping` → `Paused`; `Paused`/`Queued` unchanged.
3. emits `TaskList` and `TaskStateChanged` for changed tasks.
4. calls `start_next()` (only Queued tasks auto-run).

`run_entries` before queueing a file:
```rust
if matches!(
    entry.status,
    EntryStatus::Copied | EntryStatus::Verified | EntryStatus::Moved | EntryStatus::Deleted
) {
    bytes_done += entry.size;
    files_done += 1;
    continue;
}
```
`files_failed` still counts ScanError; `files_skipped` counts `Skipped`.
`resume_task` for a paused task with no active task sets `Running`, emits, and spawns the runner (does not re-scan; entries are persisted). If active/scanning exists, keep it paused.

- [ ] **Step 4: Run the resume test and the gate**

Run: `cargo test -p omnicopy-core --test resume`
Expected: PASS.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/tests/resume.rs
git commit -m "feat: recover interrupted tasks and skip completed files"
```

---

### Task 4: Task list, selection, deletion and preference commands

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Test: `crates/omnicopy-core/tests/task_admin.rs`

**Interfaces:**
- Consumes: `Store::all_tasks`, `delete_task`, `clear_history`, `preferences`, `set_preferences`.
- Produces:

```rust
impl EngineHandle {
    pub fn load_task(&self, id: TaskId) -> Result<(), EngineError>;
    pub fn delete_task(&self, id: TaskId) -> Result<(), EngineError>;
    pub fn clear_history(&self) -> Result<(), EngineError>;
    pub fn load_preferences(&self) -> Result<(), EngineError>;
    pub fn set_preferences(&self, prefs: Preferences) -> Result<(), EngineError>;
}
```

Events: `TaskList { tasks: Vec<TaskSummary> }`, `TaskSelected { task_id }`, `PreferencesChanged { preferences: Preferences }`.
Commands: `LoadTask`, `DeleteTask`, `ClearHistory`, `LoadPreferences`, `SetPreferences`, `Recover`.

- [ ] **Step 1: Write the failing admin tests**

```rust
// crates/omnicopy-core/tests/task_admin.rs
use omnicopy_core::engine::{spawn, EngineEvent};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec!["/src".into()],
        targets: vec!["/dst".into()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn task_list_and_selection_are_emitted() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(dir.path().join("db.sqlite")).unwrap();
    let id = store.create_task(&task()).unwrap().id;
    store.set_task_state(id, TaskState::Done).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();

    let mut saw_list = false;
    while let Some(event) = engine.next_event(Duration::from_millis(200)) {
        if let EngineEvent::TaskList { tasks } = event {
            assert_eq!(tasks.len(), 1);
            saw_list = true;
            break;
        }
    }
    assert!(saw_list);

    engine.load_task(id).unwrap();
    let mut saw_selected = false;
    let mut saw_entries = false;
    for _ in 0..10 {
        match engine.next_event(Duration::from_millis(200)) {
            Some(EngineEvent::TaskSelected { task_id }) => {
                assert_eq!(task_id, id);
                saw_selected = true;
            }
            Some(EngineEvent::EntriesLoaded { task_id, .. }) => {
                assert_eq!(task_id, id);
                saw_entries = true;
            }
            Some(_) => {}
            None => break,
        }
        if saw_selected && saw_entries {
            break;
        }
    }
    assert!(saw_selected && saw_entries);
}

#[test]
fn deleting_a_done_task_removes_it_and_emits_a_new_list() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(dir.path().join("db.sqlite")).unwrap();
    let id = store.create_task(&task()).unwrap().id;
    store.set_task_state(id, TaskState::Done).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.delete_task(id).unwrap();

    let mut saw_empty = false;
    for _ in 0..10 {
        match engine.next_event(Duration::from_millis(200)) {
            Some(EngineEvent::TaskList { tasks }) if tasks.is_empty() => {
                saw_empty = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(saw_empty);
}

#[test]
fn preferences_are_loaded_and_saved() {
    let dir = tempdir().unwrap();
    let store = Store::open(dir.path().join("db.sqlite")).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.load_preferences().unwrap();
    let mut loaded = None;
    for _ in 0..10 {
        if let Some(EngineEvent::PreferencesChanged { preferences }) =
            engine.next_event(Duration::from_millis(200))
        {
            loaded = Some(preferences);
            break;
        }
    }
    let loaded = loaded.expect("preferences event");
    assert!(loaded.verify_after_copy);

    engine
        .set_preferences(Preferences {
            verify_after_copy: false,
            threads: 2,
            algorithm: HashAlgorithm::Blake3,
            history_days: 1,
        })
        .unwrap();
    let mut saved = None;
    for _ in 0..10 {
        if let Some(EngineEvent::PreferencesChanged { preferences }) =
            engine.next_event(Duration::from_millis(200))
        {
            saved = Some(preferences);
            break;
        }
    }
    let saved = saved.expect("saved preferences");
    assert!(!saved.verify_after_copy);
    assert_eq!(saved.threads, 2);
    assert_eq!(saved.algorithm, HashAlgorithm::Blake3);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p omnicopy-core --test task_admin`
Expected: FAIL — commands/methods/events missing.

- [ ] **Step 3: Implement the admin commands**

- `TaskSummary` built from `TaskRecord` (`created_at`, sources, targets, totals).
- `emit_task_list()` reads `store.all_tasks()` and sends `TaskList`; call after create, finish, delete, clear, recover.
- `LoadTask(id)` sends `TaskSelected`, `TaskStateChanged` (current state), and `EntriesLoaded` with `snapshot_of` for each entry.
- `DeleteTask(id)`: ignore non-terminal tasks; delete, emit `TaskList`.
- `ClearHistory`: `store.clear_history()`, emit `TaskList`.
- `LoadPreferences` / `SetPreferences`: store + emit `PreferencesChanged`.
- `TaskCreated` should now carry state `Queued`; `TaskCreated` remains for backward compatibility.

- [ ] **Step 4: Run the admin tests and the gate**

Run: `cargo test -p omnicopy-core --test task_admin`
Expected: PASS (3 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/tests/task_admin.rs
git commit -m "feat: expose task history and preferences through the engine"
```

---

### Task 5: GUI task history sidebar

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/history_ui.rs`

**Interfaces:**
- Consumes: `TaskSummary`, `TaskList`, `TaskSelected`, `EntriesLoaded`.
- Produces:
  - `AppState { tasks: Vec<TaskSummary>, selected: Option<TaskId> }`.
  - `Message::{SelectTask(TaskId), DeleteTask(TaskId), ClearHistory}`.
  - Sidebar lists every task; clicking loads it; a Delete button deletes the selected terminal task; Clear history button clears terminal tasks.

- [ ] **Step 1: Write the failing UI-state tests**

```rust
// crates/omnicopy-gui/tests/history_ui.rs
use omnicopy_core::engine::{EngineEvent, TaskSummary};
use omnicopy_core::model::{TaskState, Totals};
use omnicopy_gui::app::AppState;

fn summary(id: i64) -> TaskSummary {
    TaskSummary {
        id,
        state: TaskState::Done,
        sources: vec![format!("/src/{id}").into()],
        targets: vec![format!("/dst/{id}").into()],
        totals: Totals::default(),
        created_at: id,
    }
}

#[test]
fn task_list_replaces_the_sidebar_and_keeps_the_selection() {
    let mut state = AppState::default();
    state.selected = Some(2);
    state.apply_event(EngineEvent::TaskList {
        tasks: vec![summary(1), summary(2)],
    });
    assert_eq!(state.tasks.len(), 2);
    assert_eq!(state.selected, Some(2));
    state.apply_event(EngineEvent::TaskList {
        tasks: vec![summary(1)],
    });
    assert_eq!(state.selected, None);
}

#[test]
fn task_selected_marks_the_current_task() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskSelected { task_id: 7 });
    assert_eq!(state.selected, Some(7));
    assert_eq!(state.task.as_ref().unwrap().id, 7);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p omnicopy-gui --test history_ui`
Expected: FAIL — `tasks`/`selected` and the events do not exist.

- [ ] **Step 3: Implement the sidebar and messages**

- `AppState::apply_event` handles `TaskList` (replace `tasks`; clear selection/task if the selected id disappeared), `TaskSelected` (set `selected`, create an empty `TaskView` placeholder), and updates the matching summary on `TaskStateChanged`/`TaskFinished`/`TaskCreated`.
- `Message::SelectTask(id)` sends `engine.load_task(id)`.
- `Message::DeleteTask(id)` sends `engine.delete_task(id)`.
- `Message::ClearHistory` sends `engine.clear_history()`.
- `sidebar_view` renders a scrollable column of task buttons (`state_label`, id, progress if selected) plus a Delete button for the selected terminal task and a Clear history button.
- On startup `App::new` calls `engine.recover()` and `engine.load_preferences()`; in `Poll`, if `selected` is none and `tasks` is non-empty, select the first task and `load_task` it.
- New task creation still uses the current `preferences.copy_options()`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Run: `cargo run -p omnicopy-gui --release` with two copied tasks, click between them, delete a finished one, verify the list updates.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/history_ui.rs
git commit -m "feat: add task history and selection to the sidebar"
```

---

### Task 6: Options tab backed by preferences

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/preferences_ui.rs`

**Interfaces:**
- Consumes: `Preferences`, `PreferencesChanged`, `Message::SetPreferences`.
- Produces:
  - `AppState { preferences: Preferences, preferences_draft: Preferences }`.
  - In the Options tab: Verify checkbox, Threads cycle button (1/2/4/8), Hash cycle button (CRC32/MD5/SHA1/SHA256/BLAKE3), History cycle button (Forever/1 day/1 week), Save button.
  - `Preferences::copy_options()` replaces the hardcoded `CopyOptions` used by `create_task_from_selection`.

- [ ] **Step 1: Write the failing preference UI tests**

```rust
// crates/omnicopy-gui/tests/preferences_ui.rs
use omnicopy_core::engine::EngineEvent;
use omnicopy_core::model::{HashAlgorithm, Preferences};
use omnicopy_gui::app::AppState;

#[test]
fn preferences_event_replaces_draft_and_saved() {
    let mut state = AppState::default();
    let prefs = Preferences {
        verify_after_copy: false,
        threads: 8,
        algorithm: HashAlgorithm::Blake3,
        history_days: 1,
    };
    state.apply_event(EngineEvent::PreferencesChanged { preferences: prefs.clone() });
    assert_eq!(state.preferences, prefs);
    assert_eq!(state.preferences_draft, prefs);
}

#[test]
fn copy_options_follow_the_preferences() {
    let prefs = Preferences {
        verify_after_copy: false,
        threads: 2,
        algorithm: HashAlgorithm::Md5,
        history_days: 0,
    };
    let options = prefs.copy_options();
    assert!(!options.verify_after_copy);
    assert_eq!(options.threads, 2);
    assert_eq!(options.algorithm, HashAlgorithm::Md5);
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p omnicopy-gui --test preferences_ui`
Expected: FAIL — fields/events missing.

- [ ] **Step 3: Implement the Options tab**

- Add `preferences` and `preferences_draft` to `AppState` with `Preferences::default()`.
- `PreferencesChanged` sets both.
- Options tab renders the draft controls and a Save button; the cycle buttons mutate `preferences_draft` only.
- `Message::SavePreferences` sends `engine.set_preferences(draft.clone())` and shows an error on failure.
- Replace the old Verify toggle in the toolbar/panel with the saved preference (still available on the Options tab). New tasks use `state.preferences.copy_options()`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Run: `cargo run -p omnicopy-gui --release`, change hash to BLAKE3 and threads to 2, save, create a task, confirm it uses those values (via a quick manual copy + SQLite check or UI).

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/preferences_ui.rs
git commit -m "feat: add an options tab backed by global preferences"
```

---

### Task 7: Single-instance lock

**Files:**
- Create: `crates/omnicopy-gui/src/single_instance.rs`
- Modify: `crates/omnicopy-gui/src/lib.rs`
- Modify: `crates/omnicopy-gui/src/app.rs`
- Modify: `crates/omnicopy-gui/Cargo.toml` (add `fs2 = "0.4"`)
- Test: `crates/omnicopy-gui/tests/single_instance.rs`

**Interfaces:**
- Consumes: `fs2::FileExt`, `directories::ProjectDirs`.
- Produces:

```rust
pub struct InstanceLock { /* File kept alive */ }
impl InstanceLock {
    pub fn acquire(path: &Path) -> Result<Self, LockError>;
}
pub enum LockError {
    AlreadyRunning,
    Io(std::io::Error),
}
```

- [ ] **Step 1: Write the failing lock test**

```rust
// crates/omnicopy-gui/tests/single_instance.rs
use omnicopy_gui::single_instance::{InstanceLock, LockError};
use tempfile::tempdir;

#[test]
fn a_second_lock_on_the_same_file_is_refused() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.lock");
    let first = InstanceLock::acquire(&path).unwrap();
    assert!(matches!(
        InstanceLock::acquire(&path),
        Err(LockError::AlreadyRunning)
    ));
    drop(first);
    assert!(InstanceLock::acquire(&path).is_ok());
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p omnicopy-gui --test single_instance`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement the lock and wire it into `App::new`**

- Create the parent directory, open/create the lock file, call `try_lock_exclusive`. On `WouldBlock` return `AlreadyRunning`; other IO errors return `Io`. Write the PID for diagnostics (best effort).
- `App` holds `_instance: Option<InstanceLock>`; `App::new` acquires `data_dir/omnicopy.lock` before opening the store. If busy, set `fatal = Some("OmniCopy is already running.")` and do not spawn the engine.
- Keep the lock alive for the whole app lifetime (field order: lock before engine).

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Manual: launch two instances; the second shows the fatal message and exits cleanly.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/single_instance.rs crates/omnicopy-gui/src/lib.rs crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/Cargo.toml crates/omnicopy-gui/tests/single_instance.rs
git commit -m "feat: guard the database with a single-instance lock"
```

---

### Task 8: M2 end-to-end, README and manual checklist

**Files:**
- Create: `crates/omnicopy-core/tests/m2_end_to_end.rs`
- Create: `docs/manual-test-m2.md`
- Modify: `README.md`
- Modify: `docs/superpowers/specs/2026-12-10-omnicopy-design.md` only if the M2 scope changed (it did not)
- Modify: `replica/features.csv` notes only (no `clone=yes` without the manual run)

**Interfaces:** none new.

- [ ] **Step 1: Write the failing end-to-end test**

```rust
// crates/omnicopy-core/tests/m2_end_to_end.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task(root: &std::path::Path, name: &str) -> NewTask {
    let src = root.join(format!("src-{name}"));
    let dst = root.join(format!("dst-{name}"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), name.as_bytes()).unwrap();
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn three_queued_tasks_survive_a_restart_and_finish_in_order() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("db.sqlite");
    let ids = {
        let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
        let ids = vec![
            engine.create_task(task(dir.path(), "one")).unwrap(),
            engine.create_task(task(dir.path(), "two")).unwrap(),
            engine.create_task(task(dir.path(), "three")).unwrap(),
        ];
        engine.stop(ids[0]).unwrap();
        engine.cancel_task(ids[1]).unwrap();
        ids
    };

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();
    engine.resume(ids[0]).unwrap();

    let mut finished = Vec::new();
    loop {
        match engine.next_event(Duration::from_secs(30)).unwrap() {
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Running,
            } => {
                if !finished.contains(&task_id) {
                    // only one active; record the order via TaskFinished below
                }
            }
            EngineEvent::TaskFinished { task_id, outcome } => {
                assert_eq!(outcome, TaskOutcome::Success);
                finished.push(task_id);
                if finished.len() == 2 {
                    break;
                }
            }
            _ => {}
        }
    }
    assert_eq!(finished, vec![ids[0], ids[2]]);
    assert!(dir.path().join("dst-one/src-one/a.txt").is_file());
    assert!(dir.path().join("dst-three/src-three/a.txt").is_file());
}
```

Adjust the test to the final scheduler semantics: stop the first task after it starts, cancel the second while queued, leave the third queued; after recovery, resume the paused first and let the third run. The assertion is order `[first, third]`.

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p omnicopy-core --test m2_end_to_end`
Expected: FAIL until the recovery/queue semantics are wired.

- [ ] **Step 3: Write the manual checklist and README update**

`docs/manual-test-m2.md`:
- two tasks added while one runs; they run one at a time in order;
- pause/resume the active task;
- cancel a queued task; the next starts;
- close the app mid-copy, reopen: task appears Paused, Resume finishes it without recopying completed files;
- history shows past tasks; selecting one shows its file list; delete a finished task; clear history keeps active tasks;
- Options: change threads/hash/history, save, create a task, confirm the values;
- second instance shows "already running";
- 1-day history disappears after the expiry (use a clock-injected test or manual DB edit if needed).

Update README status to "M2 queue/history/resume" and the roadmap checkboxes.

- [ ] **Step 4: Run the full gate and commit**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

```bash
git add crates/omnicopy-core/tests/m2_end_to_end.rs docs/manual-test-m2.md README.md replica/features.csv
git commit -m "test: lock m2 queue history and resume"
```

---

## Self-review notes

- Spec coverage: queue (Task 2), history/list/select/delete (Tasks 1, 4, 5), restart recovery and file-level resume (Task 3), preferences (Tasks 1, 4, 6), single-instance lock (Task 7), E2E/docs (Task 8). Reorder is deferred (feature matrix says should).
- Review Focus tests: queue order (Task 2/8), resume skip (Task 3), delete safety (Tasks 1/4), preferences isolation (Tasks 1/6), second engine (Task 7), cancel queued (Tasks 2/8).
- Types stay consistent: `Preferences`, `TaskSummary`, `TaskList`, `TaskSelected`, `PreferencesChanged`, `InstanceLock`.
- The manual M2 checklist is the gate for flipping any `features.csv` row.
