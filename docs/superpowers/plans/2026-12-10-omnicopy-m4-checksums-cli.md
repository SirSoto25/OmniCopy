# OmniCopy M4 — Test mode, checksum files and CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Read-only integrity testing, checksum file generation/validation, clipboard verification, and a headless CLI over the same engine.

**Architecture:** A checksum module parses/renders `.md5/.sha1/.sha256/.blake3/.sfv/.crc32` files. The engine gets `test` (no target) and `verify` (compare stored source hashes to the target) modes plus `save_checksums` and `verify_checksum_file`. A new `omnicopy-cli` crate drives the engine headless with TeraCopy-compatible switches and exit codes.

**Tech Stack:** Rust 2024, existing engine/store/hash crates, clap 4 for the CLI.

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (M4), `replica/recon.md` F05/F06/F08/F15, `replica/features.csv`.

## Global Constraints

- M1–M3 constraints apply: atomic copy, per-entry errors, serial queue, no TeraCopy assets.
- `Test` reads sources only; `Verify` reads the target and compares against the stored source hash; neither writes the target.
- Checksum files are UTF-8 text, one `<hash>  <relative path>` per line, LF; the format follows `sha256sum` so `sha256sum -c` accepts it.
- CLI exit codes: 0 success, 2 completed with errors, 1 fatal, 3 cancelled, 4 engine busy. `--json` writes one JSON object per event to stdout.
- CLI switches: `--skip-all`, `--overwrite-all`, `--overwrite-older`, `--overwrite-diff-size`, `--rename-copied`, `--rename-destination`, `--no-close`/`--close` (accepted, no-op headless), `--no-verify`, `--hash <algo>`, `--threads N`.
- No new GUI screens; the File List checksum/verify buttons live in the existing toolbar area (M5 will add the dedicated tab).

## Review Focus

1. A test task with no target never writes anything and reports per-file readability.
2. Verify detects a corrupted target via the stored source hash and reports mismatch, not success.
3. A generated checksum file round-trips through the parser and validates a re-copied tree.
4. The CLI is headless (no iced), returns documented exit codes, and never starts a second engine against a locked database.
5. Clipboard verification accepts `<hash>` or `<hash>  <name>` and rejects garbage.
6. Checksum parsing rejects malformed lines and mixed algorithms instead of inventing hashes.

---

### Task 1: Checksum file format

**Files:**
- Create: `crates/omnicopy-core/src/checksum.rs`
- Modify: `crates/omnicopy-core/src/model.rs` (extension ↔ algorithm helpers)
- Modify: `crates/omnicopy-core/src/lib.rs`
- Test: `crates/omnicopy-core/tests/checksum.rs`

**Interfaces:**
- Consumes: `HashAlgorithm`.
- Produces:

```rust
pub struct ChecksumEntry { pub hash: String, pub relative_path: String }
pub struct ChecksumFile { pub algorithm: HashAlgorithm, pub entries: Vec<ChecksumEntry> }
pub fn extension_for(algorithm: HashAlgorithm) -> &'static str;
pub fn algorithm_for_extension(extension: &str) -> Option<HashAlgorithm>;
pub fn render(algorithm: HashAlgorithm, entries: &[(String, String)]) -> String; // (hash, relative path)
pub fn parse(text: &str, algorithm: HashAlgorithm) -> Result<Vec<ChecksumEntry>, ParseError>;
pub fn parse_from_clipboard(text: &str) -> Option<(HashAlgorithm, Vec<ChecksumEntry>)>;
```

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/checksum.rs
use omnicopy_core::checksum::{algorithm_for_extension, extension_for, parse, parse_from_clipboard, render};
use omnicopy_core::model::HashAlgorithm;

#[test]
fn extensions_round_trip() {
    for algorithm in [HashAlgorithm::Crc32, HashAlgorithm::Md5, HashAlgorithm::Sha1, HashAlgorithm::Sha256, HashAlgorithm::Blake3] {
        let extension = extension_for(algorithm);
        assert_eq!(algorithm_for_extension(extension), Some(algorithm));
    }
    assert_eq!(algorithm_for_extension("sfv"), Some(HashAlgorithm::Crc32));
    assert_eq!(algorithm_for_extension("txt"), None);
}

#[test]
fn render_and_parse_round_trip() {
    let text = render(
        HashAlgorithm::Sha256,
        &[("aa".into(), "src/a.txt".into()), ("bb".into(), "src/b b.txt".into())],
    );
    assert!(text.contains("  src/a.txt\n"));
    let entries = parse(&text, HashAlgorithm::Sha256).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].relative_path, "src/b b.txt");
    assert_eq!(entries[0].hash, "aa");
}

#[test]
fn parse_accepts_gnu_binary_marker_and_crlf() {
    let text = "a9993e364706816aba3e25717850c26c9cd0d89d *src/a.txt\r\n";
    let entries = parse(text, HashAlgorithm::Sha1).unwrap();
    assert_eq!(entries[0].relative_path, "src/a.txt");
    assert_eq!(entries[0].hash.len(), 40);
}

#[test]
fn parse_rejects_malformed_lines() {
    let text = "not-a-hash  src/a.txt\n";
    assert!(parse(text, HashAlgorithm::Sha256).is_err());
    let wrong_length = "aa  src/a.txt\n";
    assert!(parse(wrong_length, HashAlgorithm::Sha256).is_err());
}

#[test]
fn clipboard_detects_algorithm() {
    let sha = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let (algorithm, entries) = parse_from_clipboard(sha).unwrap();
    assert_eq!(algorithm, HashAlgorithm::Sha1);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].relative_path.is_empty() || entries[0].relative_path == "clipboard");

    let with_name = "900150983cd24fb0d6963f7d28e17f72  a.txt";
    let (algorithm, entries) = parse_from_clipboard(with_name).unwrap();
    assert_eq!(algorithm, HashAlgorithm::Md5);
    assert_eq!(entries[0].relative_path, "a.txt");

    assert!(parse_from_clipboard("hello world").is_none());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test checksum`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement the format**

- `extension_for`: crc32 → `sfv`, md5 → `md5`, sha1 → `sha1`, sha256 → `sha256`, blake3 → `blake3`; `algorithm_for_extension` also accepts `crc32`/`crc` and upper case.
- `render`: `format!("{hash}  {path}\n")` joined in input order.
- `parse`: split on `\n`, trim `\r`, skip empty lines and `#` comments; a line is `<hex><space><space|*><path>` or a bare `<hex>`; validate hex and expected length per algorithm (crc32 8, md5 32, sha1 40, sha256 64, blake3 64); otherwise `ParseError::Line { number, reason }`.
- `parse_from_clipboard`: trim; if one token of valid length → detect algorithm by length (8 crc32, 32 md5, 40 sha1, 64 sha256 or blake3 by hex length; prefer sha256 then blake3 and record both? Use sha256 for 64) with empty path; otherwise parse `<hash>[ *] <path>` and detect by hash length; return `None` when nothing matches.
- `ParseError` is `thiserror` with `Line { number: usize, reason: String }`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test checksum`
Expected: PASS (5 tests).

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/checksum.rs crates/omnicopy-core/src/model.rs crates/omnicopy-core/src/lib.rs crates/omnicopy-core/tests/checksum.rs
git commit -m "feat: add checksum file format and clipboard parsing"
```

---

### Task 2: Test and verify modes in the engine

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/engine/event.rs`
- Modify: `crates/omnicopy-core/src/store.rs`
- Test: `crates/omnicopy-core/tests/test_verify.rs`

**Interfaces:**
- Consumes: `hash_file`, `verify_file`, `TaskKind::Test`, `TaskKind::Verify`.
- Produces:
  - `EngineHandle::test(sources: Vec<PathBuf>) -> Result<TaskId, EngineError>` and `verify(task_id)`.
  - `Command::Test { sources, reply }`, `Command::Verify(TaskId)`.
  - `Store::set_entry_target_hash(entry_id, target_id, hash)`.
  - `TaskKind::Test` tasks have no targets (target list empty is allowed for Test).
  - `TaskKind::Verify` on a terminal copy task: resets and re-runs targets, comparing to `source_hash`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/test_verify.rs
use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn copy_task(src: &std::path::Path, dst: &std::path::Path) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src.to_path_buf()],
        targets: vec![dst.to_path_buf()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn test_mode_reads_sources_without_writing() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let before: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.test(vec![src.clone()]).unwrap();
    let mut tested = 0;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Tested => tested += 1,
            EngineEvent::TaskFinished { task_id, outcome } if task_id == id => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(tested, 1);
    let after: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(before.len(), after.len());
}

#[test]
fn verify_detects_a_corrupted_target() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();

    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.create_task(copy_task(&src, &dst)).unwrap();
    loop {
        if let EngineEvent::TaskFinished { task_id, .. } = engine.next_event(Duration::from_secs(10)).unwrap()
            && task_id == id
        {
            break;
        }
    }
    fs::write(dst.join("src/a.txt"), b"abd").unwrap();
    engine.verify(id).unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Mismatch => {
                assert_eq!(entry.source_hash.as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
                break;
            }
            EngineEvent::TaskFinished { .. } => panic!("verify finished without a mismatch"),
            _ => {}
        }
    }
    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Done);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test test_verify`
Expected: FAIL — methods missing.

- [ ] **Step 3: Implement**

- `create_task` allows empty targets only for `TaskKind::Test`; the scan target becomes `sources[0]` for path mapping but no `file_target_states` rows and no writes.
- `begin_scan`/`start_runner` branch on `task.kind`:
  - `Test`: create `TaskControl` from any source root, for each file `hash_file` → `EntryStatus::Tested` + source_hash; errors → `Error`; no target.
  - `Verify`: for each entry with a target and a stored `source_hash`, `verify_file(dest)` → `Verified` or `Mismatch`; missing source hash → `Skipped` with message; update target state/hash.
- `EngineHandle::test(sources)` sends `Command::Test` and returns the id via reply.
- `Command::Verify(id)`: only for terminal tasks; set `Queued`, insert TaskControl (targets from store), `start_next()`.
- `run_entries` skips write work for Test/Verify; keep `run_entries` copy path unchanged.
- `Store::set_entry_target_hash` updates `file_target_states.target_hash`.
- `export`/report path unchanged.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test test_verify`
Expected: PASS on Unix for both; Windows runs `test_mode_reads_sources_without_writing` and `verify_detects_a_corrupted_target`.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/store.rs crates/omnicopy-core/tests/test_verify.rs
git commit -m "feat: add read-only test and target verify modes"
```

---

### Task 3: Save and verify checksum files

**Files:**
- Modify: `crates/omnicopy-core/src/engine/mod.rs`
- Modify: `crates/omnicopy-core/src/store.rs`
- Test: `crates/omnicopy-core/tests/checksum_engine.rs`

**Interfaces:**
- Consumes: `checksum::{render, parse, extension_for}`.
- Produces:
  - `EngineHandle::save_checksums(task_id, destination: PathBuf, algorithm, from_source: bool)`.
  - `EngineHandle::verify_checksum_file(task_id, file: PathBuf)`.
  - `Command::SaveChecksums { .. }`, `Command::VerifyChecksumFile { .. }`.
  - `Store::set_checksum_file(task_id, algorithm, path)`.

- [ ] **Step 1: Write the failing tests**

```rust
// crates/omnicopy-core/tests/checksum_engine.rs
use omnicopy_core::engine::{EngineEvent, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn copied(root: &std::path::Path) -> (omnicopy_core::engine::EngineHandle, TaskId, std::path::PathBuf) {
    let src = root.join("src");
    let dst = root.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.create_task(NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst.clone()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }).unwrap();
    loop {
        if let EngineEvent::TaskFinished { task_id, .. } = engine.next_event(Duration::from_secs(10)).unwrap()
            && task_id == id
        {
            break;
        }
    }
    (engine, id, dst)
}

#[test]
fn saves_and_verifies_a_checksum_file() {
    let dir = tempdir().unwrap();
    let (engine, id, dst) = copied(dir.path());
    let file = dir.path().join("checks.txt");
    engine.save_checksums(id, file.clone(), HashAlgorithm::Sha256, false).unwrap();
    loop {
        if let EngineEvent::LogLine { line, .. } = engine.next_event(Duration::from_secs(10)).unwrap()
            && line.contains("checksums written")
        {
            break;
        }
    }
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  src/a.txt"));

    fs::write(dst.join("src/a.txt"), b"abd").unwrap();
    engine.verify_checksum_file(id, file).unwrap();
    let mut mismatched = false;
    for _ in 0..10 {
        if let EngineEvent::EntryUpdated { entry, .. } = engine.next_event(Duration::from_millis(200)).unwrap()
            && entry.status == EntryStatus::Mismatch
        {
            mismatched = true;
            break;
        }
    }
    assert!(mismatched);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-core --test checksum_engine`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `save_checksums`: read entries with `Copied/Verified/Tested` and a source hash, build `(hash, relative_path)` using the target-relative path when saving from the target, render with `checksum::render`, write the file, persist a `checksum_files` row, emit `LogLine("checksums written to ...")`; `from_source` controls which root is used for the relative path and whether hashes are recomputed from the source.
- `verify_checksum_file`: parse with the file extension algorithm (fallback to task algorithm), for each entry join the target root + relative path, `verify_file`, emit `EntryUpdated` statuses; missing files → `Error`.
- Add `Store::set_checksum_file`.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-core --test checksum_engine`
Expected: PASS.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-core/src/engine crates/omnicopy-core/src/store.rs crates/omnicopy-core/tests/checksum_engine.rs
git commit -m "feat: save and verify checksum files"
```

---

### Task 4: CLI crate

**Files:**
- Create: `crates/omnicopy-cli/Cargo.toml`
- Create: `crates/omnicopy-cli/src/main.rs`
- Create: `crates/omnicopy-cli/src/run.rs`
- Modify: `Cargo.toml` (member)
- Test: `crates/omnicopy-cli/tests/cli.rs`

**Interfaces:**
- Consumes: `EngineHandle`, `TaskOutcome`, `ConflictPolicy`, `Preferences`, `Store`.
- Produces: `omnicopy <copy|move|test|verify|savehashes> <src...> [dst] [flags]` with the documented exit codes.

- [ ] **Step 1: Write the failing CLI tests**

```rust
// crates/omnicopy-cli/tests/cli.rs
use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_omnicopy")
}

#[test]
fn copy_succeeds_and_exits_zero() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .args(["copy", src.to_str().unwrap(), dst.to_str().unwrap(), "--data-dir", dir.join("data").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn partial_copy_exits_two() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("missing-target.txt"), b"x").unwrap();
    let out = Command::new(bin())
        .args(["copy", src.to_str().unwrap(), "/proc/definitely-not-writable", "--data-dir", dir.join("data").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn json_mode_prints_events() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .args(["copy", src.to_str().unwrap(), dst.to_str().unwrap(), "--json", "--data-dir", dir.join("data").to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"TaskFinished\""));
}

#[test]
fn unknown_operation_exits_one() {
    let out = Command::new(bin()).args(["frobnicate"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}
```

The partial-copy test assumes a writable temp dir but an unwritable target on Linux; on Windows it uses a path with an illegal name (`C:\\<nul>`) and asserts code 2 as well. Use `/dev/full` only where available; otherwise create a read-only directory and skip as root.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-cli`
Expected: FAIL — crate missing.

- [ ] **Step 3: Implement**

- `Cargo.toml`: member `crates/omnicopy-cli`, dependency `clap = { version = "4", features = ["derive"] }`, `omnicopy-core`.
- `main.rs`: clap derive; `--data-dir` (default: `ProjectDirs` data dir); map switches to `ConflictPolicy`; open the store (locked → exit 4); `copy/move` create a task and wait; `test` creates a Test task; `verify` verifies a checksum file or a task; `--json` prints each event as JSON (derive `Serialize` on a CLI event DTO, not the core enum, to keep the output stable).
- `run.rs`: `run_copy(engine, task) -> i32` loops events, maps `TaskOutcome` to exit codes, prints progress lines to stderr in human mode, and answers `ConflictRequested` with the flag-selected policy.
- `move` is accepted but behaves as copy + source delete only when the engine supports it; if not implemented, exit 1 with "move is not supported in this build" (documented).

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-cli`
Expected: PASS on Linux; Windows covered by CI.

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml crates/omnicopy-cli
git commit -m "feat: add the headless cli"
```

---

### Task 5: GUI test/verify buttons and checksum actions

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/checksum_ui.rs`

**Interfaces:**
- Consumes: engine test/verify/checksum APIs.
- Produces: toolbar buttons `Test`, `Verify`, `Save checksums`, and a `Verify from clipboard` action in the operation panel for the selected task.

- [ ] **Step 1: Write the failing UI tests**

```rust
// crates/omnicopy-gui/tests/checksum_ui.rs
use omnicopy_core::model::HashAlgorithm;
use omnicopy_gui::app::{AppState, checksum_extension};

#[test]
fn checksum_extension_matches_the_algorithm() {
    assert_eq!(checksum_extension(HashAlgorithm::Sha256), "sha256");
    assert_eq!(checksum_extension(HashAlgorithm::Crc32), "sfv");
}

#[test]
fn test_mode_clears_targets() {
    let mut state = AppState::default();
    state.prepare_test();
    assert!(state.test_mode);
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test checksum_ui`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `Message::{TestSources, VerifyTask, SaveChecksums, VerifyFromClipboard}`.
- `TestSources` sends `engine.test(vec![source])`; `VerifyTask` sends `engine.verify(selected)`; `SaveChecksums` opens a save dialog defaulting to `checksums.<ext>` and sends `save_checksums`; `VerifyFromClipboard` reads `iced::clipboard::read` via a task and calls `verify_checksum_file` after writing the clipboard text to a temp file, or uses the new engine method for clipboard text if added.
- `AppState.test_mode` and `prepare_test()` reset the target.
- Show `Tested`/`Verified` statuses already handled by the file list glyphs.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui`
Expected: PASS.

Run: `cargo run -p omnicopy-gui --release` and exercise Test, Verify, Save checksums, Verify from clipboard.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/checksum_ui.rs
git commit -m "feat: add test verify and checksum actions to the gui"
```

---

### Task 6: M4 end-to-end and docs

**Files:**
- Create: `crates/omnicopy-core/tests/m4_end_to_end.rs`
- Create: `docs/manual-test-m4.md`
- Modify: `README.md`
- Modify: `replica/features.csv` notes only

**Interfaces:** none.

- [ ] **Step 1: Write the failing E2E**

Copy a tree, test it, save a SHA-256 checksum file, modify a target, verify the checksum file (mismatch), restore, verify again (match). Also run the CLI against the same tree in a test (`Command::new(env!("CARGO_BIN_EXE_omnicopy"))` is only available in the CLI crate, so keep the CLI assertion in `crates/omnicopy-cli/tests/cli.rs` and assert the engine path here).

- [ ] **Step 2: Run it and fix**

Run: `cargo test -p omnicopy-core --test m4_end_to_end`
Expected: PASS.

- [ ] **Step 3: Manual checklist and README**

`docs/manual-test-m4.md`: test mode on a flash drive, verify after deliberate corruption, save and re-verify checksum files for all five algorithms, clipboard verify with a valid and an invalid hash, CLI copy/test/savehashes, exit codes 0/2/1/4, `--json` output, and no GUI dependency in the CLI.
README: status M4, roadmap M0–M4 done, CLI usage block.

- [ ] **Step 4: Full gate and commit**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: PASS.

```bash
git add crates/omnicopy-core/tests/m4_end_to_end.rs docs/manual-test-m4.md README.md replica/features.csv
git commit -m "test: lock m4 test verify checksums and cli"
```

---

## Self-review notes

- Spec coverage: Test (F05), Verify (F06), checksum files (F08), CLI (F15), GUI actions (Task 5), docs (Task 6).
- Review Focus tests: no-write test (Task 2), verify mismatch (Task 2), checksum round-trip (Tasks 1/3), CLI exit codes/headless (Task 4), clipboard (Task 1), malformed parsing (Task 1).
- Types: `ChecksumEntry`, `ChecksumFile`, `ParseError`, `checksum_extension`, `prepare_test`.
- Move remains unimplemented in the engine; the CLI documents it and exits 1 until M5.
