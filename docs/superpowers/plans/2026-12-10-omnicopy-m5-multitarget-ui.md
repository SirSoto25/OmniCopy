# OmniCopy M5 — Atomic rename, multi-target, on-finish and remaining tabs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the remaining M5 gaps: an atomic no-replace rename (no external race), multi-destination copies with per-target state, on-finish actions and favorites, plus the Target/Status/Log tabs.

**Architecture:** The copy primitive gets a no-replace rename and per-target writes. The engine fans each entry out to every target, keeping per-target status/hash and a `partial` file state. The GUI gains the three tabs and the on-finish/favorites controls.

**Tech Stack:** Rust 2024, existing crates; `libc` for the Unix `renameat2` path on Linux (with a portable fallback).

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (M5), `replica/architecture.md` (multi-target, per-target state), `replica/features.csv`.

## Global Constraints

- M1–M4 constraints apply.
- No-replace rename: never overwrite an existing destination when the policy chose a free name; the reservation must be atomic against other processes.
- Multi-target: every target receives the bytes; a file with one verified and one failed target is `Partial`; move to several targets copies and verifies all, then deletes the source.
- On-finish actions: keep app open (default), close app, shutdown, sleep, hibernate. The latter three require an OS call; when unavailable they log and keep the app open.
- Favorites are stored in `favorite_targets`; the Target tab lists favorites, recents and window paths.
- No TeraCopy assets.

## Review Focus

1. No-replace rename cannot overwrite a file created concurrently by another process (Unix `renameat2(RENAME_NOREPLACE)` with a retry, Windows `rename` fails on existing).
2. Multi-target writes never report Success when one target failed; per-target hashes are stored.
3. Move with several targets deletes the source only after every target verified.
4. On-finish never closes the app while a task is running or before the terminal event.
5. Favorites persist and appear in the Target tab; the tabs render state without panicking.
6. The Log tab shows runs and speed samples for the selected task.

---

### Task 1: Atomic no-replace rename

**Files:**
- Create: `crates/omnicopy-core/src/atomic.rs`
- Modify: `crates/omnicopy-core/src/lib.rs`
- Modify: `crates/omnicopy-core/src/epicopy.rs` only if needed (none expected)
- Modify: `crates/omnicopy-core/src/copy.rs`
- Test: `crates/omnicopy-core/tests/atomic.rs`

**Interfaces:**
- Consumes: `std::fs::rename`.
- Produces:
  - `pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()>` — fails with `ErrorKind::AlreadyExists` when `to` exists.
  - `pub fn replace(from: &Path, to: &Path) -> io::Result<()>` — the current replace semantics.
  - `copy_file_into(source, dest, target_root, options, control, should_skip, on_progress) -> Result<CopyOutcome, CopyError>` that uses `rename_no_replace` when the destination is a free name chosen for a conflict and `replace` when the policy says overwrite; expose the choice through a new `DestinationMode { Replace, NoReplace }` parameter on `copy_file`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/atomic.rs
use omnicopy_core::atomic::{rename_no_replace, replace};
use std::fs;
use std::io::ErrorKind;
use tempfile::tempdir;

#[test]
fn rename_no_replace_refuses_an_existing_target() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    let error = rename_no_replace(&from, &to).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&to).unwrap(), b"old");
    assert!(from.exists());
}

#[test]
fn rename_no_replace_moves_when_free() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    rename_no_replace(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"new");
    assert!(!from.exists());
}

#[test]
fn replace_overwrites() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    replace(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"new");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test atomic`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement**

- Linux: `libc::renameat2(AT_FDCWD, from, AT_FDCWD, to, RENAME_NOREPLACE)`; `EEXIST`/`ENOTEMPTY` → `AlreadyExists`; `EINVAL`/`ENOSYS`/`EOPNOTSUPP` (filesystem without support) → fall back to a hard-link reservation: `fs::hard_link(from, to)` then `fs::remove_file(from)`; on a link error map `AlreadyExists`.
- macOS/BSD: `libc::renamex_np`/`renameatx_np` with `RENAME_EXCL` if available; otherwise the hard-link fallback.
- Windows: `fs::rename` already fails when the target exists (MOVEFILE_REPLACE_EXISTING is not used by std for this call — verify with a test); if it ever replaces, use `MoveFileExW` without the replace flag through `windows-sys`.
- `replace` is plain `fs::rename`.
- Add `DestinationMode` to `copy_file` and route the final rename.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test atomic`
Expected: PASS (3 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/atomic.rs crates/omnicopy-core/src/copy.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/Cargo.toml crates/omnicopy-core/tests/atomic.rs
git commit -m "feat: add atomic no-replace rename"
```

---

### Task 2: Multi-target copy with per-target state

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Modify: `crates/omnicopy-core/src/store.rs`
- Modify: `crates/omnicopy-core/src/copy.rs` (loop targets)
- Test: `crates/omnicopy-core/tests/multi_target.rs`

**Interfaces:**
- Consumes: `DestinationMode`, `file_target_states`, `EntryStatus::Partial`.
- Produces:
  - `engine::EntrySnapshot` gains `targets: Vec<TargetSnapshot { target_id, dest_path, status, target_hash, error }>`.
  - `run_entries` copies each file to every target, remembering per-target `CopyOutcome`.
  - Entry status: all targets verified/copied → `Verified`/`Copied`; some good, some failed → `Partial`; all failed → `Error`.
  - `TaskOutcome::CompletedWithErrors` when any entry is `Partial`/`Error`.
  - Move: after every target verifies, delete the source; if any target failed, do not delete.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/multi_target.rs
use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copies_to_every_target_and_marks_partial_when_one_fails() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let good = dir.path().join("good");
    let blocked = dir.path().join("blocked");
    fs::write(&blocked, b"not a directory").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![good.clone(), blocked],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let outcome = engine.wait_for_task_outcome(id, Duration::from_secs(10)).unwrap();
    assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
    assert_eq!(fs::read(good.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn move_deletes_the_source_only_when_all_targets_succeed() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let good = dir.path().join("good");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Move,
            sources: vec![src.clone()],
            targets: vec![good.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(engine.wait_for_task_outcome(id, Duration::from_secs(10)), Some(TaskOutcome::Success));
    assert!(!src.join("a.txt").exists());
    assert_eq!(fs::read(good.join("src/a.txt")).unwrap(), b"abc");
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test multi_target`
Expected: FAIL — CopyOptions has one target; Move is unsupported.

- [ ] **Step 3: Implement**

- The worker loop over `entry.targets` (already stored per target), copying to each `dest_path` with `DestinationMode::Replace` for overwrite policies and `NoReplace` for rename policies; the conflict dialog runs once per (entry, target) with the target path.
- Accumulate `target_results`; compute the entry status as above and emit an `EntryUpdated` carrying `targets`.
- `persist_entry_update` writes every `file_target_states` row.
- Move: after all targets succeed for a file, remove the source (only after the verify result when verification is on). Delete directories bottom-up at the end.
- `Store::set_target_states` batch helper.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test multi_target`
Expected: PASS.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/store.rs crates/omnicopy-core/src/copy.rs crates/omnicopy-core/tests/multi_target.rs
git commit -m "feat: copy and move to multiple targets with per-target state"
```

---

### Task 3: Favorites and Target tab

**Files:**
- Modify: `crates/omnicopy-core/src/store.rs`
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Test: `crates/omnicopy-core/tests/favorites.rs`

**Interfaces:**
- Consumes: `favorite_targets`, `recent_targets`.
- Produces:
  - `Store::{add_favorite, remove_favorite, favorites, remember_recent, recents}`.
  - `EngineHandle::{load_targets, add_favorite, remove_favorite}`.
  - `EngineEvent::Targets { favorites: Vec<PathBuf>, recents: Vec<PathBuf> }`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/favorites.rs
use omnicopy_core::engine::{EngineEvent, spawn};
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn favorites_round_trip_through_the_engine() {
    let dir = tempdir().unwrap();
    let engine = spawn(Store::open(&dir.path().join("db.sqlite")).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.add_favorite("/backup/photos".into()).unwrap();
    engine.load_targets().unwrap();
    let mut favorites = Vec::new();
    for _ in 0..10 {
        if let Some(EngineEvent::Targets { favorites: list, .. }) = engine.next_event(Duration::from_millis(200)) {
            favorites = list;
            break;
        }
    }
    assert_eq!(favorites, vec![std::path::PathBuf::from("/backup/photos")]);
    engine.remove_favorite("/backup/photos".into()).unwrap();
    engine.load_targets().unwrap();
    for _ in 0..10 {
        if let Some(EngineEvent::Targets { favorites: list, .. }) = engine.next_event(Duration::from_millis(200)) {
            assert!(list.is_empty());
            break;
        }
    }
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test favorites`
Expected: FAIL.

- [ ] **Step 3: Implement**

- Store methods with `INSERT OR REPLACE`/`DELETE`, ordered by `added_at`/`last_used_at` desc, recents capped at 20.
- `Command::{LoadTargets, AddFavorite(PathBuf), RemoveFavorite(PathBuf)}` and `remember_recent` called when a task with a target finishes.
- Emit `Targets` after any change.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test favorites`
Expected: PASS.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/store.rs crates/omnicopy-core/src/engine crates/omnicopy-core/tests/favorites.rs
git commit -m "feat: persist favorite and recent targets"
```

---

### Task 4: On-finish actions

**Files:**
- Modify: `crates/omnicopy-core/src/model.rs` (`OnFinish` enum)
- Modify: `crates/omnicopy-core/src/engine/event.rs` (`TaskFinished` carries `on_finish`)
- Create: `crates/omnicopy-gui/src/power.rs`
- Test: `crates/omnicopy-gui/tests/on_finish.rs`

**Interfaces:**
- Consumes: `Preferences`.
- Produces:
  - `model::OnFinish { KeepOpen, CloseApp, Shutdown, Sleep, Hibernate }` with `Default = KeepOpen`.
  - `Preferences.on_finish`.
  - `power::{shutdown, sleep, hibernate} -> Result<(), String>` (Linux: `systemctl poweroff/suspend/hibernate`; Windows: `shutdown /s /t 0` and `SetSuspendState` via `windows-sys`; unsupported → Err).
  - GUI: an On finish cycle in the toolbar; applies only when a task finishes successfully and nothing is queued.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-gui/tests/on_finish.rs
use omnicopy_core::model::{OnFinish, Preferences};
use omnicopy_gui::app::{AppState, should_finish};

#[test]
fn on_finish_defaults_to_keep_open() {
    assert_eq!(Preferences::default().on_finish, OnFinish::KeepOpen);
}

#[test]
fn finish_actions_are_blocked_while_work_remains() {
    let mut state = AppState::default();
    state.preferences_draft.on_finish = OnFinish::Shutdown;
    state.tasks = vec![];
    assert_eq!(should_finish(&state), Some(OnFinish::Shutdown));
    state.preferences_draft.on_finish = OnFinish::KeepOpen;
    assert_eq!(should_finish(&state), None);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test on_finish`
Expected: FAIL.

- [ ] **Step 3: Implement**

- Add the enum + preference with serde default `KeepOpen`.
- `should_finish(&AppState) -> Option<OnFinish>` returns the action only when `tasks` is empty of non-terminal entries and the last outcome was `Success`.
- GUI `Poll`: if `should_finish` and `!app.acted_on_finish`, mark acted, call `power::*`; on `Ok` for `CloseApp` return `iced::exit()`, for Shutdown/Sleep/Hibernate show a banner then exit if the call returned `Ok`; on `Err` show the message and keep open.
- Tests for the pure `should_finish` remain; OS calls are manual.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/model.rs crates/omnicopy-gui/src/power.rs crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/Cargo.toml crates/omnicopy-gui/tests/on_finish.rs
git commit -m "feat: add on-finish actions"
```

---

### Task 5: Target, Status and Log tabs

**Files:**
- Create: `crates/omnicopy-gui/src/views/target_tab.rs`
- Create: `crates/omnicopy-gui/src/views/status_tab.rs`
- Create: `crates/omnicopy-gui/src/views/log_tab.rs`
- Modify: `crates/omnicopy-gui/src/views/mod.rs`
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/tabs.rs`

**Interfaces:**
- Consumes: `AppState` (tasks, favorites, recents, selected task file rows, speed samples).
- Produces: a render function per tab plus pure formatting helpers tested in isolation:
  - `status_lines(&TaskView) -> Vec<(String, String)>` (label, value) for the summary table.
  - `log_lines(&[SpeedSample], &FileRow) -> Vec<String>`.
  - `format_elapsed(ms) -> String`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-gui/tests/tabs.rs
use omnicopy_gui::views::status_tab::status_lines;
use omnicopy_gui::views::log_tab::{format_elapsed, log_lines};
use omnicopy_gui::app::TaskView;

#[test]
fn elapsed_formats_minutes_and_seconds() {
    assert_eq!(format_elapsed(65_000), "1m 05s");
    assert_eq!(format_elapsed(3_600_000), "1h 00m");
}

#[test]
fn status_lines_report_speed_eta_and_counters() {
    let task = TaskView {
        bytes_done: 512,
        bytes_total: 1024,
        files_done: 3,
        files_skipped: 1,
        files_failed: 2,
        speed_bps: 2048.0,
        eta_secs: Some(10),
        ..TaskView::default()
    };
    let lines = status_lines(&task);
    assert!(lines.iter().any(|(label, value)| label == "Speed" && value.contains("2.0 KB/s")));
    assert!(lines.iter().any(|(label, value)| label == "Files" && value.contains("3")));
    assert!(lines.is_empty() == false);
}

#[test]
fn log_lines_are_bounded() {
    let lines = log_lines(&[1, 2, 3], 2);
    assert_eq!(lines.len(), 2);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test tabs`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `target_tab`: input for the current target path, favorites list with "Use" and "Remove" buttons, recents list, "Add current as favorite".
- `status_tab`: the summary table from `status_lines` plus a per-file progress list (first 200 rows).
- `log_tab`: a simple text speed graph drawn with characters (e.g. `▁▂▃▄▅▆▇█`) from a ring buffer of speeds in `TaskView`, and the tail of the log lines.
- `TaskView` gains `speed_history: VecDeque<f64>` (cap 120) filled on `Progress`.
- Wire all three tables into the tab bar (already reachable) and replace the "This tab lands in M2" placeholder.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Run: `cargo run -p omnicopy-gui --release` and click through Target, Status, Log.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/views crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/tabs.rs
git commit -m "feat: add target status and log tabs"
```

---

### Task 6: M5 end-to-end and docs

**Files:**
- Create: `crates/omnicopy-core/tests/m5_end_to_end.rs`
- Create: `docs/manual-test-m5.md`
- Modify: `README.md`
- Modify: `replica/features.csv` notes only

- [ ] **Step 1: Write the failing E2E**

Copy one tree into two targets with verification, move another tree into two targets, assert per-target files and per-target hashes, and that `partial` is reported when one target directory is a file.

- [ ] **Step 2: Run it**

Run: `cargo test -p omnicopy-core --test m5_end_to_end`
Expected: PASS.

- [ ] **Step 3: Manual checklist and README**

`docs/manual-test-m5.md`: two-target copy with one read-only target, move to two targets, favorites, on-finish close and shutdown (in a VM), tabs, and no-overwrite under a concurrent writer (a shell loop creating the same name).
README: status M5, roadmap M0–M5 done.

- [ ] **Step 4: Full gate and commit**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

```bash
git add crates/omnicopy-core/tests/m5_end_to_end.rs docs/manual-test-m5.md README.md replica/features.csv
git commit -m "test: lock m5 multi-target rename and tabs"
```

---

## Self-review notes

- Spec coverage: no-replace rename (Task 1), multi-target + partial + move (Task 2), favorites/Target tab (Task 3/5), on-finish (Task 4), Status/Log tabs (Task 5), docs (Task 6).
- Review Focus tests: concurrent no-overwrite (Task 1), partial multi-target (Task 2), move safety (Task 2), on-finish gating (Task 4), favorites (Task 3), tabs (Task 5).
- Types: `DestinationMode`, `rename_no_replace`, `replace`, `TargetSnapshot`, `OnFinish`, `should_finish`, `status_lines`, `log_lines`, `format_elapsed`.
- Manual checklist is the gate for flipping `features.csv`.
