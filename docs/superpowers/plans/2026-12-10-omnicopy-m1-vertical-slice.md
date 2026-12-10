# OmniCopy M1 — Vertical Slice Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Copy one file/folder set to one target with live progress, a file list, and post-copy hash verification — the smallest end-to-end slice that proves the engine, the store and the iced UI.

**Architecture:** Rust workspace. `omnicopy-core` owns the model, SQLite store, scanner, hashers, copy engine and an engine thread that talks to the UI over channels. `omnicopy-gui` is an iced 0.14 app that polls engine events and renders a TeraCopy-shaped window with original visuals. Files are written to `<name>.omnicopy.part` and renamed into place only after fsync.

**Tech Stack:** Rust 2024 (MSRV 1.99), iced 0.14, rusqlite 0.43 (bundled SQLite), crossbeam-channel, walkdir, filetime, fs2, crc32fast / md-5 / sha1 / sha2 / blake3, tempfile for tests.

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (read with `replica/architecture.md`, `replica/schema.sql`, `replica/features.csv`).

## Global Constraints

- Edition 2024, `rust-version = "1.99"`, license `MIT OR Apache-2.0`.
- GUI is iced 0.14; database is SQLite via `rusqlite` with `bundled`.
- No async runtime and no `unsafe` code in M1.
- Defaults: 1 MiB chunk (`1 << 20`), 2 buffers per worker, 4 threads, verify after copy **on**, SHA-256.
- Engine progress events are coalesced to 10 Hz.
- The database file is local-only and created with `0600` permissions on Unix.
- Every destination file is written as a sibling `<name>.omnicopy.part` and renamed only after `flush` + `sync_all`; a failure/cancel removes the part.
- One entry error never aborts the task; it becomes a persisted per-entry error.
- No TeraCopy name, logo, icons, screenshots, UI copy or code. The UI follows the information architecture, not the visual identity.
- All code, comments, commits and docs in English.
- Tests must pass on Linux and Windows CI. Unix-only tests are `#[cfg(unix)]`; symlink tests skip cleanly when the platform refuses to create links.
- M1 excludes: move, queue beyond one task at a time, conflict dialog (existing targets are overwritten), history UI, reports, CLI, preferences, compact mode.

## Review Focus

These are the failure modes most likely to hurt a user, and each gets a test in the task that owns the code.

1. **Kill or cancel mid-file** must never leave a destination file that looks complete; the old file stays, the part is removed, the entry is not `copied`. (Task 5, Task 7, manual Task 11.)
2. **Two sources with the same destination name** (e.g. `x/a.txt` and `y/a.txt`) must not silently overwrite each other; the later one is renamed `a (2).txt`. (Task 3.)
3. **An existing destination** is replaced only after the new file is complete and synced; a failed copy leaves the original bytes untouched. (Task 5.)
4. **An unreadable file or folder** is a per-entry `error`/`scan_error`; the rest of the task completes. (Task 6.)
5. **A malicious or broken relative path** (`..`, absolute, symlink escape) can never write outside the target. (Task 3.)
6. **A 100,000-entry list** must build only the visible rows, not 100k widgets. (Task 9.)

---

### Task 1: Workspace, CI, and the core contracts

**Files:**
- Create: `Cargo.toml`
- Create: `.gitignore`
- Create: `rustfmt.toml`
- Create: `crates/omnicopy-core/Cargo.toml`
- Create: `crates/omnicopy-core/src/lib.rs`
- Create: `crates/omnicopy-core/src/error.rs`
- Create: `crates/omnicopy-core/src/model.rs`
- Create: `crates/omnicopy-core/src/platform.rs`
- Create: `.github/workflows/ci.yml`
- Test: `crates/omnicopy-core/tests/model_contract.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `TaskId`, `EntryId`, `TargetId` (`i64`); `TaskKind`, `TaskState` with `is_terminal()`, `EntryStatus`, `EntryKind`, `HashAlgorithm`, `PathMode`, `CopyOptions` with `Default`, `NewTask`, `EntryDraft`, `Totals`; `PlatformOps` trait and `SystemPlatform`; `CoreError`.

- [ ] **Step 1: Write the failing contract test**

```rust
// crates/omnicopy-core/tests/model_contract.rs
use omnicopy_core::model::{CopyOptions, HashAlgorithm, TaskState};

#[test]
fn copy_options_defaults_are_the_documented_values() {
    let options = CopyOptions::default();
    assert_eq!(options.chunk_bytes, 1 << 20);
    assert_eq!(options.buffers_per_worker, 2);
    assert_eq!(options.threads, 4);
    assert!(options.verify_after_copy);
    assert_eq!(options.algorithm, HashAlgorithm::Sha256);
    assert!(options.overwrite);
}

#[test]
fn only_done_failed_cancelled_are_terminal() {
    for state in [TaskState::Done, TaskState::Failed, TaskState::Cancelled] {
        assert!(state.is_terminal(), "{state:?} should be terminal");
    }
    for state in [
        TaskState::Queued,
        TaskState::Scanning,
        TaskState::Running,
        TaskState::Paused,
        TaskState::Stopping,
        TaskState::Verifying,
    ] {
        assert!(!state.is_terminal(), "{state:?} should not be terminal");
    }
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p omnicopy-core --test model_contract`
Expected: FAIL — the workspace or the `omnicopy_core` crate does not exist.

- [ ] **Step 3: Create the workspace and the types**

`Cargo.toml` (workspace) with `resolver = "2"`, members `["crates/omnicopy-core"]`, and `[workspace.package] edition = "2024"`, `rust-version = "1.99"`, `license = "MIT OR Apache-2.0"`. `crates/omnicopy-core/Cargo.toml` declares the dependencies listed in Global Constraints plus `serde`, `serde_json`, `thiserror`, `tracing`, and dev-dependency `tempfile = "3"`.

`model.rs` defines:

```rust
pub type TaskId = i64;
pub type EntryId = i64;
pub type TargetId = i64;

pub enum TaskKind { Copy, Move, Test, Verify, Delete }
pub enum TaskState { Queued, Scanning, Running, Paused, Stopping, Verifying, Done, Failed, Cancelled }
impl TaskState { pub fn is_terminal(self) -> bool }

pub enum EntryStatus { Pending, Reading, Writing, Copied, Tested, Verified, Moved, Skipped, Error, ScanError, Deleted, Mismatch, Partial }
pub enum EntryKind { File, Dir, Symlink }
pub enum HashAlgorithm { Crc32, Md5, Sha1, Sha256, Blake3 }
pub enum PathMode { AppendName, AppendSourcePath }

pub struct CopyOptions {
    pub chunk_bytes: usize,
    pub buffers_per_worker: usize,
    pub threads: usize,
    pub verify_after_copy: bool,
    pub algorithm: HashAlgorithm,
    pub overwrite: bool,
}

pub struct NewTask {
    pub kind: TaskKind,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub options: CopyOptions,
    pub path_mode: PathMode,
}

pub struct EntryDraft {
    pub source_root: PathBuf,
    pub source_path: PathBuf,
    pub relative_path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub mtime_ms: Option<i64>,
    pub attributes: Option<String>,
    pub error: Option<String>,
}

pub struct Totals { pub files: u64, pub folders: u64, pub bytes: u64 }
```

All public enums derive `Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize`; `CopyOptions`, `NewTask`, `EntryDraft` and `Totals` derive `Debug, Clone, PartialEq, Serialize, Deserialize`. `CopyOptions::default()` returns the Global Constraints values.

`error.rs` defines `CoreError` with `thiserror`, variants `Io { path, source }`, `Store(String)`, `Engine(String)`, `Cancelled`, `Busy`.

`platform.rs` defines:

```rust
pub trait PlatformOps: Send + Sync {
    fn volume_id(&self, path: &Path) -> Option<String>;
    fn fs_type(&self, path: &Path) -> Option<String>;
    fn free_bytes(&self, path: &Path) -> Option<u64>;
}
pub struct SystemPlatform;
```

`SystemPlatform` uses `fs2::available_space` for `free_bytes`; on Unix `volume_id` is `metadata.dev().to_string()`, elsewhere `None`; `fs_type` returns `None` in M1. `lib.rs` exports `pub mod error; pub mod model; pub mod platform;`.

`Error`, `HashAlgorithm` etc. get serde `snake_case` renames so they match the SQLite CHECK values.

CI workflow runs on `ubuntu-latest` and `windows-latest`: checkout, `dtolnay/rust-toolchain@stable` with `rustfmt, clippy`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

`.gitignore` ignores `/target`, `*.omnicopy.part`, and `replica/screens/`.

- [ ] **Step 4: Run the test and the full gate**

Run: `cargo test -p omnicopy-core --test model_contract`
Expected: PASS (2 tests).

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git init
git add .
git commit -m "feat: scaffold omnicopy workspace and core contracts"
```

---

### Task 2: SQLite store and schema

**Files:**
- Create: `crates/omnicopy-core/migrations/001_init.sql` (copy of `replica/schema.sql`)
- Create: `crates/omnicopy-core/src/store.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/store.rs`

**Interfaces:**
- Consumes: `TaskId`, `TargetId`, `NewTask`, `EntryDraft`, `TaskState`, `EntryStatus`, `CopyOptions`, `Totals`.
- Produces:

```rust
pub struct Store;
impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError>;
    pub fn open_in_memory() -> Result<Self, StoreError>;
    pub fn create_task(&mut self, new: &NewTask) -> Result<CreatedTask, StoreError>;
    pub fn insert_entries(&mut self, task_id: TaskId, targets: &[TargetRecord], entries: &[EntryDraft]) -> Result<(), StoreError>;
    pub fn task(&self, id: TaskId) -> Result<TaskRecord, StoreError>;
    pub fn entries(&self, id: TaskId) -> Result<Vec<StoredEntry>, StoreError>;
    pub fn set_task_state(&mut self, id: TaskId, state: TaskState) -> Result<(), StoreError>;
    pub fn set_task_totals(&mut self, id: TaskId, totals: Totals) -> Result<(), StoreError>;
    pub fn set_entry_status(&mut self, id: EntryId, status: EntryStatus, error: Option<&str>) -> Result<(), StoreError>;
    pub fn set_entry_hash(&mut self, id: EntryId, hash: &str) -> Result<(), StoreError>;
    pub fn set_target_state(&mut self, entry_id: EntryId, target_id: TargetId, status: EntryStatus, hash: Option<&str>, error: Option<&str>) -> Result<(), StoreError>;
    pub fn delete_task(&mut self, id: TaskId) -> Result<(), StoreError>;
    pub fn recoverable_tasks(&self) -> Result<Vec<TaskRecord>, StoreError>;
}
pub struct CreatedTask { pub id: TaskId, pub targets: Vec<TargetRecord> }
pub struct TargetRecord { pub id: TargetId, pub path: PathBuf }
pub struct TaskRecord { pub id, kind, state, sources: Vec<PathBuf>, targets: Vec<PathBuf>, options: CopyOptions, path_mode: PathMode, totals: Totals, error: Option<String> }
pub struct StoredEntry { pub id, task_id, source_root, source_path, relative_path, kind, size, mtime_ms, status, source_hash, error_message, targets: Vec<EntryTargetState> }
pub struct EntryTargetState { pub target_id: TargetId, pub dest_path: PathBuf, pub status: EntryStatus, pub target_hash: Option<String>, pub error_message: Option<String> }
```

- [ ] **Step 1: Write the failing store tests**

```rust
// crates/omnicopy-core/tests/store.rs
use omnicopy_core::model::*;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use tempfile::tempdir;

fn draft(rel: &str) -> EntryDraft {
    EntryDraft {
        source_root: PathBuf::from("/src"),
        source_path: PathBuf::from("/src").join(rel),
        relative_path: PathBuf::from("src").join(rel),
        kind: EntryKind::File,
        size: 11,
        mtime_ms: Some(1_700_000_000_000),
        attributes: None,
        error: None,
    }
}

fn new_task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![PathBuf::from("/src")],
        targets: vec![PathBuf::from("/dst")],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn task_and_entries_round_trip() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store.insert_entries(created.id, &created.targets, &[draft("a.txt")]).unwrap();

    let task = store.task(created.id).unwrap();
    assert_eq!(task.state, TaskState::Queued);
    assert_eq!(task.targets, vec![PathBuf::from("/dst")]);
    assert_eq!(task.path_mode, PathMode::AppendName);

    let entries = store.entries(created.id).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].relative_path, PathBuf::from("src/a.txt"));
    assert_eq!(entries[0].status, EntryStatus::Pending);
    assert_eq!(entries[0].targets[0].dest_path, PathBuf::from("/dst/src/a.txt"));
    assert_eq!(entries[0].targets[0].status, EntryStatus::Pending);
}

#[test]
fn state_changes_are_persisted() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store.insert_entries(created.id, &created.targets, &[draft("a.txt")]).unwrap();
    let entry = store.entries(created.id).unwrap().remove(0);

    store.set_task_state(created.id, TaskState::Running).unwrap();
    store.set_entry_status(entry.id, EntryStatus::Copied, None).unwrap();
    store.set_entry_hash(entry.id, "abc").unwrap();
    store.set_target_state(entry.id, created.targets[0].id, EntryStatus::Copied, Some("abc"), None).unwrap();

    assert_eq!(store.task(created.id).unwrap().state, TaskState::Running);
    let reloaded = store.entries(created.id).unwrap().remove(0);
    assert_eq!(reloaded.status, EntryStatus::Copied);
    assert_eq!(reloaded.source_hash.as_deref(), Some("abc"));
    assert_eq!(reloaded.targets[0].target_hash.as_deref(), Some("abc"));
}

#[test]
fn check_constraints_reject_invalid_states() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.sqlite");
    let mut store = Store::open(&path).unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store.insert_entries(created.id, &created.targets, &[draft("a.txt")]).unwrap();
    drop(store);

    let conn = rusqlite::Connection::open(&path).unwrap();
    assert!(conn.execute("update tasks set state = 'nonsense' where id = ?1", [created.id]).is_err());
    assert!(conn.execute("update file_entries set status = 'nonsense' where task_id = ?1", [created.id]).is_err());
}

#[test]
fn deleting_a_task_cascades_to_entries_and_targets() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store.insert_entries(created.id, &created.targets, &[draft("a.txt")]).unwrap();
    store.delete_task(created.id).unwrap();
    assert!(store.task(created.id).is_err());
    assert!(store.entries(created.id).unwrap().is_empty());
}

#[test]
fn recoverable_tasks_are_the_non_terminal_ones() {
    let mut store = Store::open_in_memory().unwrap();
    let a = store.create_task(&new_task()).unwrap().id;
    let b = store.create_task(&new_task()).unwrap().id;
    let c = store.create_task(&new_task()).unwrap().id;
    store.set_task_state(a, TaskState::Queued).unwrap();
    store.set_task_state(b, TaskState::Paused).unwrap();
    store.set_task_state(c, TaskState::Done).unwrap();
    let ids: Vec<_> = store.recoverable_tasks().unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![a, b]);
}

#[test]
fn data_survives_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.sqlite");
    let id = {
        let mut store = Store::open(&path).unwrap();
        let created = store.create_task(&new_task()).unwrap();
        store.insert_entries(created.id, &created.targets, &[draft("a.txt")]).unwrap();
        created.id
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.task(id).unwrap().sources, vec![PathBuf::from("/src")]);
    assert_eq!(store.entries(id).unwrap().len(), 1);
}
```

`delete_task` is required by the cascade test; it is in the interface above.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omnicopy-core --test store`
Expected: FAIL — `omnicopy_core::store` does not exist.

- [ ] **Step 3: Implement the store**

Copy `replica/schema.sql` into `migrations/001_init.sql`, then in `store.rs` apply it with `include_str!("../migrations/001_init.sql")` and `execute_batch`. Open connections with `PRAGMA foreign_keys = ON` and `PRAGMA journal_mode = WAL` (in-memory databases fall back to the memory journal). On Unix, create the DB file with mode `0600` before opening.

Store `sources`/`options` as JSON in `tasks`, `path_mode` as text, and timestamps as unix milliseconds (`SystemTime::now()`). `create_task` inserts one `task_targets` row per target and returns `CreatedTask`. `insert_entries` writes the entry plus one `file_target_states` row per target with `dest_path = target.join(relative_path)` and initial status `Pending`, all inside one transaction. `entries` loads entries ordered by `sort_index, id`, then their target states. `recoverable_tasks` selects `state IN ('queued','scanning','running','paused','stopping')` ordered by `created_at, id`. `set_target_state` accepts only target-valid statuses (`Pending`, `Writing`, `Copied`, `Verified`, `Skipped`, `Error`, `Mismatch`, `Deleted`); callers map `Reading` to `Writing` and anything else to `Pending`. Map CHECK/JSON errors to `StoreError`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omnicopy-core --test store`
Expected: PASS (6 tests).

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/migrations crates/omnicopy-core/src/store.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/store.rs
git commit -m "feat: add sqlite store for tasks entries and targets"
```

---

### Task 3: Path mapping, cancellation, and the scanner

**Files:**
- Create: `crates/omnicopy-core/src/cancel.rs`
- Create: `crates/omnicopy-core/src/paths.rs`
- Create: `crates/omnicopy-core/src/scan.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/paths.rs`
- Test: `crates/omnicopy-core/tests/scan.rs`

**Interfaces:**
- Consumes: `EntryDraft`, `EntryKind`, `PathMode`, `Totals`.
- Produces:

```rust
#[derive(Clone, Default)] pub struct CancelToken;
impl CancelToken {
    pub fn cancel(&self);
    pub fn is_cancelled(&self) -> bool;
    pub fn reset(&self);
}

pub fn destination(target: &Path, relative: &Path) -> Result<PathBuf, PathError>;
pub fn part_path(dest: &Path) -> Result<PathBuf, PathError>;

pub struct Scanned { pub entries: Vec<EntryDraft>, pub totals: Totals, pub issues: usize }
pub fn scan_task(
    roots: &[PathBuf],
    target: &Path,
    mode: PathMode,
    cancel: &CancelToken,
    on_progress: impl FnMut(Totals),
) -> Result<Scanned, ScanError>;
```

- [ ] **Step 1: Write the failing path tests**

```rust
// crates/omnicopy-core/tests/paths.rs
use omnicopy_core::paths::{destination, part_path};
use std::path::{Path, PathBuf};

#[test]
fn joins_target_and_relative_path() {
    let got = destination(Path::new("/backup"), Path::new("Fotos/2024/a.jpg")).unwrap();
    assert_eq!(got, PathBuf::from("/backup/Fotos/2024/a.jpg"));
}

#[test]
fn rejects_parent_components() {
    assert!(destination(Path::new("/backup"), Path::new("../evil.txt")).is_err());
    assert!(destination(Path::new("/backup"), Path::new("ok/../../evil.txt")).is_err());
}

#[test]
fn rejects_absolute_relative_paths() {
    let absolute = if cfg!(windows) { Path::new("C:\\evil.txt") } else { Path::new("/evil.txt") };
    assert!(destination(Path::new("/backup"), absolute).is_err());
}

#[test]
fn part_file_is_a_sibling() {
    assert_eq!(part_path(Path::new("/backup/a.txt")).unwrap(), PathBuf::from("/backup/a.txt.omnicopy.part"));
}
```

- [ ] **Step 2: Write the failing scanner tests**

```rust
// crates/omnicopy-core/tests/scan.rs
use omnicopy_core::cancel::CancelToken;
use omnicopy_core::model::{EntryKind, PathMode};
use omnicopy_core::scan::scan_task;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn rels(scanned: &omnicopy_core::scan::Scanned) -> Vec<String> {
    let mut v: Vec<_> = scanned.entries.iter()
        .map(|e| e.relative_path.to_string_lossy().replace('\\', "/"))
        .collect();
    v.sort();
    v
}

#[test]
fn scans_files_dirs_and_empty_dirs() {
    let src = tempdir().unwrap();
    let root = src.path().join("Fotos");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(root.join("a.jpg"), b"aaa").unwrap();
    fs::write(root.join("sub/b.jpg"), b"bb").unwrap();

    let scanned = scan_task(&[root.clone()], Path::new("/backup"), PathMode::AppendName, &CancelToken::default(), |_| {}).unwrap();

    assert_eq!(rels(&scanned), vec![
        "Fotos".to_string(), "Fotos/a.jpg".into(), "Fotos/empty".into(),
        "Fotos/sub".into(), "Fotos/sub/b.jpg".into(),
    ]);
    assert_eq!(scanned.totals.files, 2);
    assert_eq!(scanned.totals.folders, 3);
    assert_eq!(scanned.totals.bytes, 5);
}

#[test]
fn accepts_file_roots() {
    let src = tempdir().unwrap();
    let file = src.path().join("a.txt");
    fs::write(&file, b"hi").unwrap();
    let scanned = scan_task(&[file], Path::new("/backup"), PathMode::AppendName, &CancelToken::default(), |_| {}).unwrap();
    assert_eq!(rels(&scanned), vec!["a.txt".to_string()]);
    assert_eq!(scanned.entries[0].kind, EntryKind::File);
}

#[test]
fn duplicate_destinations_are_renamed_not_overwritten() {
    let src = tempdir().unwrap();
    fs::create_dir_all(src.path().join("x")).unwrap();
    fs::create_dir_all(src.path().join("y")).unwrap();
    let a = src.path().join("x/a.txt");
    let b = src.path().join("y/a.txt");
    fs::write(&a, b"one").unwrap();
    fs::write(&b, b"two").unwrap();

    let scanned = scan_task(&[a, b], Path::new("/backup"), PathMode::AppendName, &CancelToken::default(), |_| {}).unwrap();
    assert_eq!(rels(&scanned), vec!["a (2).txt".to_string(), "a.txt".to_string()]);
    assert_eq!(scanned.entries.iter().filter(|e| e.relative_path.to_string_lossy().contains("(2)")).count(), 1);
}

#[test]
fn append_source_path_keeps_the_parent_chain() {
    #[cfg(unix)]
    {
        let src = tempdir().unwrap();
        let nested = src.path().join("home/user/Fotos");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("a.jpg"), b"a").unwrap();
        let scanned = scan_task(&[nested], Path::new("/backup"), PathMode::AppendSourcePath, &CancelToken::default(), |_| {}).unwrap();
        assert!(rels(&scanned).iter().any(|r| r.ends_with("home/user/Fotos/a.jpg")));
    }
}

#[test]
fn cancellation_stops_the_walk() {
    let src = tempdir().unwrap();
    fs::write(src.path().join("a.txt"), b"a").unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    let result = scan_task(&[src.path().to_path_buf()], Path::new("/backup"), PathMode::AppendName, &cancel, |_| {});
    assert!(matches!(result, Err(omnicopy_core::scan::ScanError::Cancelled)));
}

#[cfg(unix)]
#[test]
fn unreadable_directory_becomes_an_issue_not_a_failure() {
    use std::os::unix::fs::PermissionsExt;
    let src = tempdir().unwrap();
    let locked = src.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    let scanned = scan_task(&[src.path().to_path_buf()], Path::new("/backup"), PathMode::AppendName, &CancelToken::default(), |_| {}).unwrap();
    assert!(scanned.issues >= 1);
    assert!(scanned.entries.iter().any(|e| e.error.is_some()));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn file_symlinks_are_copied_as_content_and_directory_symlinks_are_skipped() {
    use std::os::unix::fs::symlink;
    let src = tempdir().unwrap();
    fs::write(src.path().join("real.txt"), b"real").unwrap();
    symlink(src.path().join("real.txt"), src.path().join("link.txt")).unwrap();
    symlink(src.path().join("real"), src.path().join("dirlink")).unwrap();
    let _ = fs::create_dir_all(src.path().join("real"));

    let scanned = scan_task(&[src.path().to_path_buf()], Path::new("/backup"), PathMode::AppendName, &CancelToken::default(), |_| {}).unwrap();
    let link = scanned.entries.iter().find(|e| e.relative_path.to_string_lossy().ends_with("link.txt")).unwrap();
    assert_eq!(link.kind, EntryKind::File);
    assert_eq!(link.size, 4);
    assert_eq!(link.error, None);
    let dirlink = scanned.entries.iter().find(|e| e.relative_path.to_string_lossy().ends_with("dirlink")).unwrap();
    assert!(dirlink.error.is_some());
}
```

- [ ] **Step 3: Run both tests to verify they fail**

Run: `cargo test -p omnicopy-core --test paths --test scan`
Expected: FAIL — modules do not exist.

- [ ] **Step 4: Implement cancellation, paths and scanner**

`CancelToken` wraps `Arc<AtomicBool>` with `Relaxed` ordering.

`destination` rejects any `Component::ParentDir`, any `Component::RootDir`/`Prefix`, and empty relative paths; then joins. `part_path` appends `.omnicopy.part` to the file name and errors if the path has no file name. `destination` is lexical on purpose: the target directory may not exist yet; canonicalization happens in tests by asserting the joined path starts with the target.

`scan_task`: for each root, use `walkdir::WalkDir::new(root)` with `follow_links(false)`. Compute the root's relative base:
- `AppendName`: `root.file_name()` (for a file root, the file name).
- `AppendSourcePath`: all normal components of the root's parent chain joined, plus the root's file name. On Windows, skip the `Prefix` component.
For each yielded entry:
- check `cancel`; return `ScanError::Cancelled`.
- on `walkdir` error, emit an `EntryDraft` with `kind: Dir`, `error: Some(message)`, increment `issues`, and continue. An unreadable folder becomes a visible row, not a fatal task error.
- `symlink_metadata`; if symlink: `metadata` (follows). If it resolves to a directory, emit an `EntryDraft` with `kind: Symlink` and `error: Some("directory symlink skipped")`, do not descend. If it resolves to a file, emit a `File` entry with the target size.
- real directory: emit `Dir`, folders += 1; do not count the root file itself as a folder.
- file: emit `File`, files += 1, bytes += size.
Call `on_progress(totals)` at most every 500 entries. After collecting, sort entries by `relative_path` so parents precede children, assign `sort_index` in the engine (or keep a field). Deduplicate `relative_path` case-sensitively: if it is already used, insert ` (n)` before the extension (`a.txt` → `a (2).txt`, then `a (3).txt`). Update `EntryDraft.relative_path` to the final value. `attributes` is `None` in M1; `mtime_ms` from `metadata.modified()`.

`ScanError` is `thiserror` with `Cancelled` and `Io { path, source }`.

- [ ] **Step 5: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test paths --test scan`
Expected: PASS (4 + 8 tests, Unix-only ones included on Linux).

Run: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/omnicopy-core/src/cancel.rs crates/omnicopy-core/src/paths.rs crates/omnicopy-core/src/scan.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/paths.rs crates/omnicopy-core/tests/scan.rs
git commit -m "feat: scan sources with safe paths and incoming collision renames"
```

---

### Task 4: Streaming hashers

**Files:**
- Create: `crates/omnicopy-core/src/hash.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/hash.rs`

**Interfaces:**
- Consumes: `HashAlgorithm`, `CancelToken`.
- Produces:

```rust
pub struct StreamHasher;
impl StreamHasher {
    pub fn new(algorithm: HashAlgorithm) -> Self;
    pub fn update(&mut self, bytes: &[u8]);
    pub fn finish(self) -> String; // lowercase hex
}
pub fn hash_bytes(algorithm: HashAlgorithm, bytes: &[u8]) -> String;
pub fn hash_file(path: &Path, algorithm: HashAlgorithm, cancel: &CancelToken, on_chunk: impl FnMut(u64)) -> Result<String, HashError>;
pub fn verify_file(path: &Path, expected_hex: &str, algorithm: HashAlgorithm, cancel: &CancelToken) -> Result<bool, HashError>;
```

- [ ] **Step 1: Write the failing hash tests**

```rust
// crates/omnicopy-core/tests/hash.rs
use omnicopy_core::cancel::CancelToken;
use omnicopy_core::hash::{hash_bytes, hash_file, verify_file, StreamHasher};
use omnicopy_core::model::HashAlgorithm;
use std::fs;
use tempfile::tempdir;

#[test]
fn known_vectors_for_abc() {
    assert_eq!(hash_bytes(HashAlgorithm::Crc32, b"abc"), "352441c2");
    assert_eq!(hash_bytes(HashAlgorithm::Md5, b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(hash_bytes(HashAlgorithm::Sha1, b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(hash_bytes(HashAlgorithm::Sha256, b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hash_bytes(HashAlgorithm::Blake3, b"abc"), "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");
}

#[test]
fn chunked_and_one_shot_agree() {
    let data = b"the quick brown fox";
    let mut hasher = StreamHasher::new(HashAlgorithm::Sha256);
    for chunk in data.chunks(4) {
        hasher.update(chunk);
    }
    assert_eq!(hasher.finish(), hash_bytes(HashAlgorithm::Sha256, data));
}

#[test]
fn hash_file_matches_bytes_and_reports_progress() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.bin");
    fs::write(&path, b"abcdef").unwrap();
    let mut seen = 0u64;
    let hex = hash_file(&path, HashAlgorithm::Sha256, &CancelToken::default(), |n| seen += n).unwrap();
    assert_eq!(hex, hash_bytes(HashAlgorithm::Sha256, b"abcdef"));
    assert_eq!(seen, 6);
}

#[test]
fn verify_file_detects_corruption() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.bin");
    fs::write(&path, b"abc").unwrap();
    let expected = hash_bytes(HashAlgorithm::Sha256, b"abc");
    assert!(verify_file(&path, &expected, HashAlgorithm::Sha256, &CancelToken::default()).unwrap());
    fs::write(&path, b"abd").unwrap();
    assert!(!verify_file(&path, &expected, HashAlgorithm::Sha256, &CancelToken::default()).unwrap());
}

#[test]
fn cancelled_hash_stops() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("big.bin");
    fs::write(&path, vec![0u8; 4 << 20]).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(hash_file(&path, HashAlgorithm::Sha256, &cancel, |_| {}).is_err());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test hash`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement the hashers**

`StreamHasher` holds one enum variant per algorithm (`crc32fast::Hasher`, `md5::Md5`, `sha1::Sha1`, `sha2::Sha256`, `blake3::Hasher`). `update` dispatches. `finish` returns hex via the `hex` crate; CRC32 returns the 8-digit lowercase `u32` formatted as `{:08x}`. `hash_file` reads with a 1 MiB buffer, checks `cancel` before each chunk, and calls `on_chunk(n)` with bytes read. `verify_file` hashes the file and compares case-insensitively.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test hash`
Expected: PASS (5 tests).

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/hash.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/hash.rs
git commit -m "feat: add streaming hashers and file verification"
```

---

### Task 5: Single-file copy with part+rename, pause and cancel

**Files:**
- Create: `crates/omnicopy-core/src/pause.rs`
- Create: `crates/omnicopy-core/src/copy.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/copy.rs`

**Interfaces:**
- Consumes: `CopyOptions`, `HashAlgorithm`, `CancelToken`, `StreamHasher`, `part_path`.
- Produces:

```rust
#[derive(Clone, Default)] pub struct PauseGate;
impl PauseGate {
    pub fn pause(&self);
    pub fn resume(&self);
    pub fn is_paused(&self) -> bool;
    pub fn wait_until_resumed(&self);
}
#[derive(Clone, Default)] pub struct CopyControl { pub cancel: CancelToken, pub pause: PauseGate }

pub struct CopyOutcome { pub bytes: u64, pub source_hash: String, pub elapsed: Duration }

pub fn copy_file(
    source: &Path,
    dest: &Path,
    options: &CopyOptions,
    control: &CopyControl,
    should_skip: &dyn Fn() -> bool,
    on_progress: impl FnMut(u64),
) -> Result<CopyOutcome, CopyError>;
```

- [ ] **Step 1: Write the failing copy tests**

```rust
// crates/omnicopy-core/tests/copy.rs
use omnicopy_core::cancel::CancelToken;
use omnicopy_core::copy::{copy_file, CopyControl, CopyError};
use omnicopy_core::model::CopyOptions;
use omnicopy_core::paths::part_path;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::tempdir;

fn options(chunk: usize) -> CopyOptions {
    CopyOptions { chunk_bytes: chunk, verify_after_copy: false, ..CopyOptions::default() }
}

#[test]
fn copies_file_reports_bytes_and_removes_the_part() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("a.txt");
    let dst = dir.path().join("out/a.txt");
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::write(&src, b"hello world").unwrap();

    let out = copy_file(&src, &dst, &options(4), &CopyControl::default(), &|| false, |_| {}).unwrap();

    assert_eq!(fs::read(&dst).unwrap(), b"hello world");
    assert_eq!(out.bytes, 11);
    assert_eq!(out.source_hash, "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9");
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn cancel_mid_file_keeps_the_old_destination_and_removes_the_part() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![7u8; 8 << 20]).unwrap();
    fs::write(&dst, b"old").unwrap();

    let control = CopyControl::default();
    let cancel = control.cancel.clone();
    let result = copy_file(&src, &dst, &options(64 << 10), &control, &|| false, |done| {
        if done > 0 {
            cancel.cancel();
        }
    });

    assert!(matches!(result, Err(CopyError::Cancelled)));
    assert_eq!(fs::read(&dst).unwrap(), b"old");
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn skip_signal_abandons_the_file_without_touching_the_destination() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![1u8; 8 << 20]).unwrap();

    let calls = std::cell::Cell::new(0u32);
    let result = copy_file(&src, &dst, &options(64 << 10), &CopyControl::default(), &|| {
        calls.set(calls.get() + 1);
        calls.get() > 1
    }, |_| {});

    assert!(matches!(result, Err(CopyError::Skipped)));
    assert!(!dst.exists());
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn pause_blocks_until_resumed() {
    use std::sync::mpsc;
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![2u8; 8 << 20]).unwrap();

    let control = CopyControl::default();
    control.pause.pause();
    let (tx, rx) = mpsc::channel();
    let c = control.clone();
    let s = src.clone();
    let d = dst.clone();
    std::thread::spawn(move || {
        let r = copy_file(&s, &d, &options(64 << 10), &c, &|| false, |_| {});
        tx.send(r.map(|o| o.bytes)).unwrap();
    });

    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    control.pause.resume();
    let bytes = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(bytes, 8 << 20);
}

#[test]
fn preserves_modification_time() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("a.txt");
    let dst = dir.path().join("b.txt");
    fs::write(&src, b"x").unwrap();
    let stamp = filetime::FileTime::from_unix_time(1_600_000_000, 0);
    filetime::set_file_mtime(&src, stamp).unwrap();

    copy_file(&src, &dst, &options(1024), &CopyControl::default(), &|| false, |_| {}).unwrap();
    assert_eq!(filetime::FileTime::from_last_modification_time(&fs::metadata(&dst).unwrap()), stamp);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test copy`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement `PauseGate` and `copy_file`**

`PauseGate` is `Arc<(Mutex<bool>, Condvar)>`; `wait_until_resumed` blocks while the flag is true.

`copy_file`:
1. Resolve `part = part_path(dest)`; create the parent dir.
2. If `dest` exists and `!options.overwrite`, return `CopyError::Exists`.
3. Open source and part (`File::create`).
4. Loop with a `Vec<u8>` of `options.chunk_bytes`:
   - if `control.cancel.is_cancelled()` → cleanup, `Cancelled`.
   - `control.pause.wait_until_resumed()`.
   - if `should_skip()` → cleanup, `Skipped`.
   - read; on 0 break; `hasher.update(&buf[..n])`; `write_all`; `on_progress(total)`.
5. `flush` + `sync_all` on the part; set the source mtime on the part with `filetime`.
6. On Unix `fs::rename(part, dest)` replaces atomically. On Windows remove the existing dest first, then rename (document the race in a comment).
7. Return `CopyOutcome`.

Any error path removes the part via a helper; `CopyError` is `thiserror` with `Io { path, source }`, `Cancelled`, `Skipped`, `Exists`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test copy`
Expected: PASS (5 tests).

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/pause.rs crates/omnicopy-core/src/copy.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/copy.rs
git commit -m "feat: copy one file atomically with pause and cancel"
```

---

### Task 6: Engine thread — create, scan, start, sequential copy

**Files:**
- Create: `crates/omnicopy-core/src/engine/mod.rs`
- Create: `crates/omnicopy-core/src/engine/event.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/engine.rs`

**Interfaces:**
- Consumes: `Store`, `NewTask`, `scan_task`, `copy_file`, `CancelToken`, `SystemPlatform`, `PathMode`.
- Produces:

```rust
pub enum Command { CreateTask(NewTask), Start(TaskId), CancelScan(TaskId), Shutdown }
pub enum TaskOutcome { Success, CompletedWithErrors, Cancelled, Failed }
pub enum EngineEvent {
    TaskCreated { task_id: TaskId, state: TaskState },
    TaskStateChanged { task_id: TaskId, state: TaskState },
    ScanProgress { task_id: TaskId, files: u64, bytes: u64 },
    EntriesLoaded { task_id: TaskId, entries: Vec<EntrySnapshot> },
    EntryUpdated { task_id: TaskId, entry: EntrySnapshot },
    Progress { task_id: TaskId, bytes_done: u64, bytes_total: u64, files_done: u32, files_skipped: u32, files_failed: u32 },
    LogLine { task_id: TaskId, line: String },
    TaskFinished { task_id: TaskId, outcome: TaskOutcome },
}
pub struct EntrySnapshot {
    pub id: EntryId,
    pub relative_path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub status: EntryStatus,
    pub source_hash: Option<String>,
    pub target_hash: Option<String>,
    pub error_message: Option<String>,
}

pub struct EngineHandle;
impl EngineHandle {
    pub fn create_task(&self, task: NewTask) -> Result<(), EngineError>;
    pub fn start(&self, id: TaskId) -> Result<(), EngineError>;
    pub fn cancel_scan(&self, id: TaskId) -> Result<(), EngineError>;
    pub fn next_event(&self, timeout: Duration) -> Option<EngineEvent>;
    pub fn drain_events(&self, max: usize) -> Vec<EngineEvent>;
}
pub fn spawn(store: Store, platform: Arc<dyn PlatformOps>) -> Result<EngineHandle, EngineError>;
```

- [ ] **Step 1: Write the failing engine test**

```rust
// crates/omnicopy-core/tests/engine.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn new_task(src: PathBuf, dst: PathBuf) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions { verify_after_copy: false, ..CopyOptions::default() },
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn creates_scans_and_copies_a_tree() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("Fotos");
    let dst = dir.path().join("backup");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::create_dir_all(src.join("empty")).unwrap();
    fs::write(src.join("a.jpg"), b"aaa").unwrap();
    fs::write(src.join("sub/b.jpg"), b"bb").unwrap();

    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(new_task(src.clone(), dst.clone())).unwrap();

    let mut task_id = 0;
    let mut saw_scanning = false;
    loop {
        let event = engine.next_event(Duration::from_secs(10)).expect("event timed out");
        match event {
            EngineEvent::TaskCreated { task_id: id, .. } => {
                task_id = id;
                engine.start(id).unwrap();
            }
            EngineEvent::TaskStateChanged { state: TaskState::Scanning, .. } => saw_scanning = true,
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }

    assert!(task_id > 0);
    assert!(saw_scanning);
    assert_eq!(fs::read(dst.join("Fotos/a.jpg")).unwrap(), b"aaa");
    assert_eq!(fs::read(dst.join("Fotos/sub/b.jpg")).unwrap(), b"bb");
    assert!(dst.join("Fotos/empty").is_dir());
}

#[test]
fn unreadable_directory_is_recorded_and_the_task_completes() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        fs::create_dir_all(src.join("ok")).unwrap();
        fs::create_dir_all(src.join("locked")).unwrap();
        fs::write(src.join("ok/a.txt"), b"a").unwrap();
        fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();

        let store = Store::open_in_memory().unwrap();
        let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
        engine.create_task(new_task(src.clone(), dst.clone())).unwrap();
        let mut statuses = Vec::new();
        loop {
            match engine.next_event(Duration::from_secs(10)).expect("event timed out") {
                EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
                EngineEvent::EntriesLoaded { entries, .. } => {
                    statuses.extend(entries.iter().map(|entry| entry.status));
                }
                EngineEvent::EntryUpdated { entry, .. } => statuses.push(entry.status),
                EngineEvent::TaskFinished { outcome, .. } => {
                    assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
                    break;
                }
                _ => {}
            }
        }
        assert!(statuses.contains(&EntryStatus::ScanError));
        fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    }
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test engine`
Expected: FAIL — `omnicopy_core::engine` missing.

- [ ] **Step 3: Implement the engine skeleton**

`spawn` creates a command channel, an event channel and an internal channel; starts one thread that owns `Store` and loops with `crossbeam_channel::select!` over commands and internal messages. `create_task` inserts the task as `Scanning`, emits `TaskCreated` + `TaskStateChanged`, and spawns a scan thread that calls `scan_task` and sends `Internal::ScanDone { task_id, entries, totals, issues }`. If `cancel_scan` arrives, call the task's `CancelToken`; the scan returns `Cancelled` and the task becomes `Cancelled`.

On `ScanDone`: insert entries with `sort_index` by enumeration order (entries with `error: Some(_)` become `EntryStatus::ScanError`, the rest `Pending`), set totals, set state `Queued`, emit `EntriesLoaded` with one `EntrySnapshot` per entry (path, kind, size, pending status), emit `ScanProgress` (final totals), and if `start` was requested while scanning, run it.

`start`: if state is `Queued`, set `Running`, spawn a sequential copy thread over file entries (create dir entries first with `create_dir_all`, skipping entries that already carry a scan error), using `copy_file` with a shared `CopyControl`. Send `Internal::EntryUpdate` before/after each file and a `TaskFinished` at the end. If state is `Scanning`, remember `pending_start = true`.

The engine thread writes every internal update to SQLite immediately in M1 (batching is M2), then forwards a clone as an `EngineEvent`. On `TaskFinished`, compute `TaskOutcome`: `Success` when no entry is `Error`/`Mismatch`/`ScanError`, `CompletedWithErrors` when some failed but files were copied, `Failed` only for a fatal task error, `Cancelled` when the stop token fired. Set the terminal state (`Done`/`Failed`/`Cancelled`) and emit `TaskStateChanged` before `TaskFinished`.

Ignore `overwrite=false` for M1 (defaults to true). `EntrySnapshot` maps entry + first target state.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test engine`
Expected: PASS (2 tests; the Unix one is skipped on Windows).

Run: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/engine.rs
git commit -m "feat: run scan and copy tasks through an engine thread"
```

---

### Task 7: Worker pool, pause/stop/skip, verification, progress and ETA

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Modify: `crates/omnicopy-core/src/copy.rs` only if a helper is missing
- Test: `crates/omnicopy-core/tests/engine_control.rs`

**Interfaces:**
- Consumes: everything from Task 6.
- Produces: `Command::Pause(TaskId)`, `Command::Resume(TaskId)`, `Command::Stop(TaskId)`, `Command::SkipCurrent(TaskId)`; `EngineEvent::Progress` gains `speed_bps: f64` and `eta_secs: Option<u64>`; `EngineHandle` gains `pause`, `resume`, `stop`, `skip_current`.

- [ ] **Step 1: Write the failing control tests**

```rust
// crates/omnicopy-core/tests/engine_control.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn big_task(src_root: &std::path::Path, dst: PathBuf) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src_root.to_path_buf()],
        targets: vec![dst],
        options: CopyOptions { chunk_bytes: 64 << 10, threads: 4, verify_after_copy: false, ..CopyOptions::default() },
        path_mode: PathMode::AppendName,
    }
}

fn copy_tree(dir: &std::path::Path, files: usize, bytes: usize) -> std::path::PathBuf {
    let root = dir.join("src");
    fs::create_dir_all(&root).unwrap();
    for i in 0..files {
        fs::write(root.join(format!("f{i}.bin")), vec![i as u8; bytes]).unwrap();
    }
    root
}

#[test]
fn verifies_copied_files() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();

    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions { verify_after_copy: true, ..CopyOptions::default() },
        path_mode: PathMode::AppendName,
    }).unwrap();

    let mut verified = false;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Verified => verified = true,
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert!(verified);
}

#[test]
fn pause_and_resume_continue_the_same_task() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 2, 64 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst.clone())).unwrap();

    let mut id = 0;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
                engine.pause(id).unwrap();
            }
            EngineEvent::TaskStateChanged { state: TaskState::Paused, .. } => {
                engine.resume(id).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/f0.bin")).unwrap().len(), 64 << 20);
}

#[test]
fn stop_leaves_no_part_files_and_reports_cancelled() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 1, 64 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst.clone())).unwrap();

    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                engine.start(task_id).unwrap();
                engine.stop(task_id).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Cancelled);
                break;
            }
            _ => {}
        }
    }
    let leftovers: Vec<_> = walkdir::WalkDir::new(&dst).into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".omnicopy.part"))
        .collect();
    assert!(leftovers.is_empty(), "part files left behind: {leftovers:?}");
}

#[test]
fn progress_reports_speed_and_eta() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 1, 8 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst)).unwrap();

    let mut saw_speed = false;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::Progress { speed_bps, .. } => {
                if speed_bps > 0.0 {
                    saw_speed = true;
                }
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert!(saw_speed);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test engine_control`
Expected: FAIL — pause/resume/stop and the speed field do not exist.

- [ ] **Step 3: Implement concurrency and control**

The copy thread becomes a small coordinator: create all `Dir` entries with `create_dir_all`, then push `File` entries into a `crossbeam_channel::unbounded` work queue consumed by `options.threads.max(1).min(files)` worker threads. Workers share `CopyControl`, a `skip_target: Arc<AtomicI64>` (the entry id to skip) and an `AtomicU64` bytes counter.

`pause` sets the gate and the engine sets state `Paused`; `resume` clears it and sets `Running`; `stop` cancels the token and sets `Stopping`; `skip_current` stores the currently active entry id in `skip_target` (workers set the id before copying and clear it after; `should_skip` compares the atomic with the entry id). A skipped file gets `EntryStatus::Skipped`, not `Error`.

The coordinator emits `Progress` at most every 100 ms: bytes done from the atomic, totals from the task, `speed_bps` as a 1-second moving average, `eta_secs = remaining / speed` when speed > 0. Emit a final progress with 100% and the run's average speed (guarantees at least one `speed_bps > 0` event for tests).

After copying a file, if `options.verify_after_copy`, call `verify_file(dest, &source_hash, algorithm, cancel)`: `true` → entry `Verified`; `false` → `Mismatch` with the message `"hash mismatch"`; target state follows. A verification IO error is an entry `Error`.

`TaskOutcome` rules from Task 6 apply. On `Cancelled`, the task state is `Cancelled`; pending entries stay `Pending` (M1 has no resume UI).

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test engine_control`
Expected: PASS (4 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS. Re-run the engine test 5 times (`for i in 1 2 3 4 5; do cargo test -p omnicopy-core --test engine_control; done`) to shake out timing flakiness.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/copy.rs crates/omnicopy-core/tests/engine_control.rs
git commit -m "feat: parallel copy workers with pause stop skip and verification"
```

---

### Task 8: iced app shell, formatting, and engine polling

**Files:**
- Create: `crates/omnicopy-gui/Cargo.toml`
- Create: `crates/omnicopy-gui/src/main.rs`
- Create: `crates/omnicopy-gui/src/app.rs`
- Create: `crates/omnicopy-gui/src/format.rs`
- Create: `crates/omnicopy-gui/src/theme.rs`
- Modify: `Cargo.toml` (add member), `.github/workflows/ci.yml` (Linux GUI deps)
- Test: `crates/omnicopy-gui/tests/format.rs`
- Test: `crates/omnicopy-gui/tests/app_state.rs`

**Interfaces:**
- Consumes: `EngineHandle`, `EngineEvent`, `TaskState`, `EntryStatus`.
- Produces: `format_bytes(u64) -> String`, `format_speed(f64) -> String`, `format_eta(Option<u64>) -> String`, `AppState` with `apply_event(&mut self, EngineEvent)` (including `EntriesLoaded`), `App` implementing iced `update`/`view`/`subscription`.

- [ ] **Step 1: Write the failing format and state tests**

```rust
// crates/omnicopy-gui/tests/format.rs
use omnicopy_gui::format::{format_bytes, format_eta, format_speed};

#[test]
fn bytes_use_binary_units_with_one_decimal() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(999), "999 B");
    assert_eq!(format_bytes(1536), "1.5 KB");
    assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
}

#[test]
fn speed_and_eta_are_human_readable() {
    assert_eq!(format_speed(1_048_576.0), "1.0 MB/s");
    assert_eq!(format_eta(Some(65)), "1m 05s");
    assert_eq!(format_eta(Some(5)), "5s");
    assert_eq!(format_eta(None), "--");
}
```

```rust
// crates/omnicopy-gui/tests/app_state.rs
use omnicopy_core::engine::{EngineEvent, TaskOutcome};
use omnicopy_core::model::{EntryStatus, TaskState};
use omnicopy_gui::app::AppState;

#[test]
fn a_task_event_creates_and_updates_the_view() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated { task_id: 7, state: TaskState::Scanning });
    assert_eq!(state.task.as_ref().unwrap().id, 7);
    assert_eq!(state.task.as_ref().unwrap().state, TaskState::Scanning);

    state.apply_event(EngineEvent::Progress {
        task_id: 7, bytes_done: 512, bytes_total: 1024, files_done: 1,
        files_skipped: 0, files_failed: 0, speed_bps: 100.0, eta_secs: Some(5),
    });
    assert_eq!(state.task.as_ref().unwrap().progress, 0.5);
    assert_eq!(state.task.as_ref().unwrap().eta_secs, Some(5));
}

#[test]
fn finished_state_is_terminal_and_clears_busy() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated { task_id: 1, state: TaskState::Running });
    state.apply_event(EngineEvent::TaskFinished { task_id: 1, outcome: TaskOutcome::Success });
    assert_eq!(state.task.as_ref().unwrap().state, TaskState::Done);
    assert!(!state.task.as_ref().unwrap().busy);
}

#[test]
fn entry_updates_replace_the_matching_row() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated { task_id: 1, state: TaskState::Running });
    state.apply_event(EngineEvent::EntriesLoaded {
        task_id: 1,
        entries: vec![omnicopy_core::engine::EntrySnapshot {
            id: 9,
            relative_path: "src/a.txt".into(),
            kind: omnicopy_core::model::EntryKind::File,
            size: 3,
            status: EntryStatus::Pending,
            source_hash: None,
            target_hash: None,
            error_message: None,
        }],
    });
    state.apply_event(EngineEvent::EntryUpdated {
        task_id: 1,
        entry: omnicopy_core::engine::EntrySnapshot {
            id: 9, relative_path: "src/a.txt".into(),
            kind: omnicopy_core::model::EntryKind::File, size: 3,
            status: EntryStatus::Copied, source_hash: Some("aa".into()),
            target_hash: Some("aa".into()), error_message: None,
        },
    });
    assert_eq!(state.task.as_ref().unwrap().files.len(), 1);
    assert_eq!(state.task.as_ref().unwrap().files[0].status, EntryStatus::Copied);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui`
Expected: FAIL — the crate does not exist.

- [ ] **Step 3: Create the GUI crate and app shell**

`crates/omnicopy-gui/Cargo.toml` depends on `omnicopy-core = { path = "../omnicopy-core" }`, `iced = "0.14"`, `rfd = "0.18"`, `directories = "6"`, `tracing = "0.1"`, `tracing-subscriber = "0.3"` (with `env-filter`), and dev-dependency `tempfile`.

`main.rs`:

```rust
fn main() -> iced::Result {
    tracing_subscriber::fmt().with_env_filter("omnicopy=info").init();
    iced::application(App::new, App::update, App::view)
        .title("OmniCopy")
        .theme(App::theme)
        .subscription(App::subscription)
        .window_size(iced::Size::new(1100.0, 720.0))
        .run()
}
```

`App::new` opens the store at `ProjectDirs::from("dev", "OmniCopy", "OmniCopy").data_dir().join("omnicopy.db")` (creating the directory), spawns the engine with `SystemPlatform`, and returns `App { engine, state: AppState::default() }`. If opening fails, return an `App` with a `fatal: Option<String>` shown in the view and no engine.

`App` renders a shell with a title bar, a left sidebar placeholder, an operation panel placeholder and a tab bar (`File List` active; `Target`, `Options`, `Status`, `Log` disabled). Task 10 fills the panel and sidebar, Task 9 fills the list.

`App::subscription` returns `iced::time::every(Duration::from_millis(100)).map(|_| Message::Poll)`.

`App::update` on `Message::Poll` drains up to 256 events and applies each to `state`; on `Message::Start` sends `engine.start` for the current task; `Message::PickSource`/`PickTarget` open `rfd::FileDialog` synchronously (M1 accepts the blocking dialog) and on selection create the task. For Task 8, only `Poll` and `TaskCreated` rendering are required; the pickers and buttons land in Task 10.

`AppState` holds `task: Option<TaskView>`; `TaskView` has `id, state, busy, progress, bytes_done, bytes_total, speed_bps, eta_secs, files: Vec<FileRow>, totals: Totals`. `apply_event` maps `TaskCreated`, `TaskStateChanged`, `EntriesLoaded` (replace `files`), `EntryUpdated` (update the row by id, inserting it if the event arrives before `EntriesLoaded`), `Progress`, `TaskFinished` (`Success` → Done, `CompletedWithErrors` → Done, `Cancelled` → Cancelled, `Failed` → Failed) and sets `busy` for Running/Scanning/Verifying.

The app functions are associated functions without `self` so they can be passed to `iced::application`: `App::new() -> App`, `App::update(&mut App, Message) -> Task<Message>`, `App::view(&App) -> Element<'_, Message>`, `App::subscription(&App) -> Subscription<Message>`, `App::theme(&App) -> Theme`.

`format.rs` uses 1024-based units (`KB`, `MB`, `GB`) with one decimal; ETA as `5s`, `1m 05s`, `1h 02m`.

`theme.rs` returns `iced::Theme::Dark` in M1 and defines the accent colour constant `#3B82F6` for later use.

- [ ] **Step 4: Update CI and run**

In `.github/workflows/ci.yml`, add a Linux-only step before cargo:

```yaml
- name: Linux GUI dependencies
  if: runner.os == 'Linux'
  run: sudo apt-get update && sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev
```

Run: `cargo test -p omnicopy-gui`
Expected: PASS (5 tests).

Run: `cargo run -p omnicopy-gui`
Expected: a dark 1100×720 window titled OmniCopy with an empty state and no crash; close it.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml crates/omnicopy-gui .github/workflows/ci.yml
git commit -m "feat: add iced app shell with engine event polling"
```

---

### Task 9: Virtualized file list

**Files:**
- Create: `crates/omnicopy-gui/src/views/mod.rs`
- Create: `crates/omnicopy-gui/src/views/file_list.rs`
- Create: `crates/omnicopy-gui/src/virtual_list.rs`
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/virtual_list.rs`

**Interfaces:**
- Consumes: `FileRow` (`id, path, status, source_hash, target_hash, size, error`), `Message::FilesScrolled(f32)`.
- Produces:

```rust
pub const ROW_HEIGHT: f32 = 28.0;
pub const OVERSCAN: usize = 6;
pub fn visible_range(scroll_y: f32, viewport_h: f32, row_h: f32, total: usize, overscan: usize) -> std::ops::Range<usize>;
```

- [ ] **Step 1: Write the failing range tests**

```rust
// crates/omnicopy-gui/tests/virtual_list.rs
use omnicopy_gui::virtual_list::visible_range;

#[test]
fn empty_list_has_an_empty_range() {
    assert_eq!(visible_range(0.0, 280.0, 28.0, 0, 6), 0..0);
}

#[test]
fn top_of_the_list_includes_overscan_after() {
    assert_eq!(visible_range(0.0, 280.0, 28.0, 100_000, 6), 0..17);
}

#[test]
fn middle_scroll_tracks_the_window() {
    let range = visible_range(28.0 * 1000.0, 280.0, 28.0, 100_000, 6);
    assert_eq!(range, 994..1017);
}

#[test]
fn bottom_of_the_list_clamps_to_total() {
    let max_scroll = 28.0 * 100_000.0 - 280.0;
    assert_eq!(visible_range(max_scroll, 280.0, 28.0, 100_000, 6), 99_984..100_000);
}
```

The formula in Task 9 Step 3 must produce these exact ranges: `visible = ceil(viewport/row) + 1` rows, `first = floor(scroll/row)`, `start = first.saturating_sub(overscan)`, `end = min(first + visible + overscan, total)`.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test virtual_list`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement the range and the view**

`virtual_list.rs` implements the formula above with `f32` clamping (`scroll_y.max(0.0)`).

`views/file_list.rs` renders the table with:
- a header row (status, path, source hash, target hash, size),
- a `scrollable` whose content is a `Column` of `space().height((start * ROW_HEIGHT) as f32)`, the visible row widgets, and `space().height(((total - end) * ROW_HEIGHT) as f32)`,
- `.on_scroll(|viewport| Message::FilesScrolled(viewport.absolute_offset().y))`,
- fixed-height rows using `container(row).height(ROW_HEIGHT)`,
- status icon text/emoji-free glyphs: `✓` copied, `✓✓` verified, `!` error, `–` pending, `»` skipped, `≠` mismatch (original glyphs, not TeraCopy assets).
- row click selects the row (`Message::RowSelected(EntryId)`), used by Task 10.

Add `AppState.file_scroll_y: f32` and `AppState.visible_files: Range<usize>`; update the range on `FilesScrolled` and on `EntryUpdated` if the total changed. Add a dev-only env switch in `App::new`: if `OMNICOPY_FAKE_ROWS` parses to N, fill `AppState.task` with N synthetic `FileRow`s named `fake/file-{i}.bin` so the 100k gate can be checked without copying.

- [ ] **Step 4: Run the tests and the manual gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS (9 tests).

Run: `OMNICOPY_FAKE_ROWS=100000 cargo run -p omnicopy-gui --release`
Expected: the window shows 100,000 synthetic rows; scrolling is smooth and memory stays bounded (no 100k widgets). Record the result in the commit message.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/views crates/omnicopy-gui/src/virtual_list.rs crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/virtual_list.rs
git commit -m "feat: virtualize the file list for 100k rows"
```

---

### Task 10: Operation panel, sidebar, toolbar and the copy controls

**Files:**
- Create: `crates/omnicopy-gui/src/views/operation_panel.rs`
- Create: `crates/omnicopy-gui/src/views/sidebar.rs`
- Create: `crates/omnicopy-gui/src/views/toolbar.rs`
- Modify: `crates/omnicopy-gui/src/app.rs`
- Modify: `crates/omnicopy-gui/src/views/mod.rs`
- Modify: `crates/omnicopy-gui/src/main.rs` only if the title needs a dynamic callback
- Test: `crates/omnicopy-gui/tests/controls.rs`

**Interfaces:**
- Consumes: `EngineHandle`, `AppState`, `FileRow`, `visible_range`.
- Produces: a usable window: pick source/target, Start/Pause/Resume/Stop/Skip, Verify checkbox, live source/target rows, progress bar, counters, sidebar task entry.

- [ ] **Step 1: Write the failing control-state tests**

```rust
// crates/omnicopy-gui/tests/controls.rs
use omnicopy_core::model::TaskState;
use omnicopy_gui::app::ControlState;

#[test]
fn start_is_enabled_only_with_a_queued_task() {
    assert!(ControlState::new(TaskState::Queued, true).can_start());
    assert!(!ControlState::new(TaskState::Running, true).can_start());
    assert!(!ControlState::new(TaskState::Queued, false).can_start());
}

#[test]
fn pause_and_stop_follow_the_task_state() {
    assert!(ControlState::new(TaskState::Running, true).can_pause());
    assert!(!ControlState::new(TaskState::Paused, true).can_pause());
    assert!(ControlState::new(TaskState::Paused, true).can_resume());
    assert!(ControlState::new(TaskState::Running, true).can_stop());
    assert!(!ControlState::new(TaskState::Done, true).can_stop());
}

#[test]
fn skip_requires_an_active_transfer() {
    assert!(ControlState::new(TaskState::Running, true).can_skip());
    assert!(!ControlState::new(TaskState::Scanning, true).can_skip());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test controls`
Expected: FAIL — `ControlState` missing.

- [ ] **Step 3: Build the three views and wire the messages**

`ControlState::new(state, has_task)` exposes `can_start`, `can_pause`, `can_resume`, `can_stop`, `can_skip` exactly as the tests require.

`toolbar.rs` renders the app title, source/target pick buttons, Start, Pause/Resume, Stop, Skip, a Verify checkbox bound to `AppState.verify_after_copy`, and the current speed in the title area. Use original icons drawn as text glyphs (`▶`, `⏸`, `⏹`, `»)`) or simple SVG assets created in this task; do not copy TeraCopy icons.

`operation_panel.rs` renders two rows:
- source: operation label (`Copying 51.8 %`), source path, per-file progress bar, `files_done / files_total`, bytes.
- target: target path, speed, ETA, total progress bar.
Below them: Pause/Skip/Stop buttons, Unattended (disabled in M1) and Verify checkboxes. Use `progress_bar(0.0..=1.0, value)`.

`sidebar.rs` renders one task entry per task with state glyph, title + percentage, a thin progress bar, source path + size, target path + free space (from `PlatformOps` if available). In M1 there is only the current task.

`App::update` handles `PickSource`, `PickTarget`, `Start`, `Pause`, `Resume`, `Stop`, `Skip`, `ToggleVerify`, `RowSelected`. `PickSource` uses `rfd::FileDialog::new().pick_folder()` (M1 folders only); `PickTarget` uses `pick_folder()`. When both exist, `create_task(NewTask { kind: Copy, sources: vec![source], targets: vec![target], options, path_mode: AppendName })`; the engine starts scanning automatically and the user presses Start. Send commands through `EngineHandle`; on error, set `AppState.error` and show a banner.

- [ ] **Step 4: Run tests and manual E2E**

Run: `cargo test -p omnicopy-gui`
Expected: PASS (12 tests).

Manual, with a real folder of at least 200 MB:

```bash
cargo run -p omnicopy-gui --release
```

1. Pick source `Fotos`, target `Backup`. The file list fills after scanning.
2. Press Start. Progress, speed and ETA move; the sidebar entry updates.
3. Press Pause; bytes stop increasing; press Resume; it continues.
4. Press Skip; the current file becomes skipped and the next one starts.
5. Press Stop; no `.omnicopy.part` remains under the target.
6. Run again with Verify checked; every row ends `✓✓` verified.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/views crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/src/main.rs crates/omnicopy-gui/tests/controls.rs
git commit -m "feat: wire copy controls operation panel sidebar and toolbar"
```

---

### Task 11: M1 end-to-end test, manual checklist, README

**Files:**
- Create: `crates/omnicopy-core/tests/m1_end_to_end.rs`
- Create: `docs/manual-test-m1.md`
- Create: `README.md`
- Modify: `replica/features.csv` (flip the M1 rows to `yes` only after the manual checklist passes)
- Test: `crates/omnicopy-core/tests/m1_end_to_end.rs`

**Interfaces:**
- Consumes: the public engine and store APIs.
- Produces: evidence that M1 works, plus the public-facing README.

- [ ] **Step 1: Write the failing end-to-end test**

```rust
// crates/omnicopy-core/tests/m1_end_to_end.rs
use omnicopy_core::engine::{spawn, EngineEvent, TaskOutcome};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copies_and_verifies_a_120_file_tree() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    for d in 0..6 {
        fs::create_dir_all(src.join(format!("d{d}/nested"))).unwrap();
        for f in 0..20 {
            fs::write(src.join(format!("d{d}/nested/f{f}.bin")), vec![(d * 20 + f) as u8; 1024]).unwrap();
        }
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst.clone()],
        options: CopyOptions { threads: 4, verify_after_copy: true, ..CopyOptions::default() },
        path_mode: PathMode::AppendName,
    }).unwrap();

    let mut verified = 0;
    loop {
        match engine.next_event(Duration::from_secs(30)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Verified => verified += 1,
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(verified, 120);
    assert_eq!(fs::read(dst.join("src/d0/nested/f0.bin")).unwrap().len(), 1024);
    assert_eq!(fs::read(dst.join("src/d5/nested/f19.bin")).unwrap(), vec![119u8; 1024]);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test m1_end_to_end`
Expected: it may pass immediately if Tasks 6–7 are correct; if it fails, fix the engine before continuing. A test that passes on first run still counts as the milestone gate; record the output.

- [ ] **Step 3: Write the manual checklist**

`docs/manual-test-m1.md`:

```markdown
# M1 manual checklist (Linux + Windows)

Copy a folder of at least 5 GB to a second location.

- [ ] Scan is visible, and Cancel scan stops it without copying anything.
- [ ] Progress, speed, ETA and file counters move.
- [ ] Pause stops byte movement; Resume continues.
- [ ] Skip marks the current file skipped and continues.
- [ ] Stop leaves no `*.omnicopy.part` file and no truncated destination file.
- [ ] Existing destination files are intact until the new copy is complete.
- [ ] Verify produces `verified` rows with matching source/target hashes.
- [ ] Two source files with the same name produce `a.txt` and `a (2).txt`.
- [ ] `kill -9` mid-copy: the destination has no file that looks complete; the part file may remain (M2 cleans stale parts).
- [ ] 100k fake rows scroll smoothly (`OMNICOPY_FAKE_ROWS=100000`).
- [ ] No panics, no unwrap on IO errors, no admin rights required.
```

- [ ] **Step 4: Write the README**

`README.md` covers: one-line pitch, current status (M1 vertical slice), a screenshot from the app (never a TeraCopy screenshot), build and run (`cargo run -p omnicopy-gui --release`), how it works (part+rename, on-the-fly hashing, SQLite), roadmap M0–M7 with M0 and M1 checked, feature matrix link, AI-assisted build note for LinkedIn, license MIT/Apache-2.0, and a "not affiliated with TeraCopy" line. No TeraCopy logo or asset.

- [ ] **Step 5: Run the full gate and commit**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: all pass.

Run: `git status` and confirm `replica/screens/` is not staged.

```bash
git add crates/omnicopy-core/tests/m1_end_to_end.rs docs/manual-test-m1.md README.md replica/features.csv
git commit -m "test: lock the m1 vertical slice and document it"
```

---

## Self-review notes

- Spec coverage: M1 copy path (Tasks 2–7), scanning (3), verification (4, 7), part+rename (5), GUI window/sidebar/panel/tabs shell (8–10), file list (9), end-to-end and docs (11). Move, queue, conflicts, history and CLI are explicitly M2+.
- Every Review Focus line has an owning test: 1 → Task 5/7, 2 → Task 3, 3 → Task 5, 4 → Task 6, 5 → Task 3, 6 → Task 9.
- Type names are consistent across tasks: `NewTask`, `EntryDraft`, `CreatedTask`, `TargetRecord`, `TaskRecord`, `StoredEntry`, `EntryTargetState`, `Scanned`, `CopyControl`, `CopyOutcome`, `EngineEvent`, `EntrySnapshot`, `ControlState`, `TaskView`.
- The plan intentionally leaves the iced widget bodies to the implementer: the tests pin the state and range math, the manual checklist pins the visual behaviour.
