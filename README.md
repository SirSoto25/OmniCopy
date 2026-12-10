# OmniCopy

Fast, verifiable file copy for Linux and Windows, rebuilt from scratch in Rust.

OmniCopy is a clean-room rebuild of the workflow TeraCopy made popular: a queue
of transfers, live speed and ETA, per-file status, hash verification, and
recovery that does not give up on the first bad file. It is not affiliated
with, endorsed by, or shipped with anything from Code Sector.

## Status

**M5 — multi-target, on-finish, favorites and tabs.** Copy one or more source trees into
a queue that runs one task at a time, with:

- a cancellable scan and live progress, speed, ETA and file counters;
- pause, resume, stop and skip;
- atomic `part` + `rename` writes, so a cancelled copy never leaves a truncated
  destination file;
- SHA-256 verification by default, with CRC32, MD5, SHA1, SHA256 and BLAKE3 in
  the engine;
- a virtualized file list that stays bounded at 100k rows;
- SQLite persistence (WAL) for tasks, entries, queue order, history and
  per-target state;
- restart recovery: an interrupted task returns `Paused`, already-copied files
  are skipped, and queued tasks resume in creation order;
- a task history sidebar with select, delete and clear;
- global preferences for verify, threads, hash, collision policy and history
  retention;
- a single-instance lock so two windows cannot write the same database;
- a destination-conflict panel with the 12 documented policies, including
  apply-to-all and unattended Skip;
- retry of failed and skipped files without recopying verified ones;
- HTML, CSV and TXT reports with per-file status, hashes and errors;
- read-only test mode and target verification against stored hashes;
- checksum files (`.md5`, `.sha1`, `.sha256`, `.blake3`, `.sfv`) that
  round-trip and validate;
- a headless CLI with documented exit codes and `--json` output;
- atomic no-replace renames, multi-target copy/move with per-target state,
  on-finish actions, favorites and the Target/Status/Log tabs.

Device-loss auto-pause, ignore lists, clone/rescan, compact-mode polish and the
Explorer shell extension are on the M6–M7 roadmap. The full 116-feature parity matrix is in
`replica/features.csv`.

## Run

```bash
cargo run -p omnicopy-gui --release
```

Headless:

```bash
cargo run -p omnicopy-cli --release -- copy ./photos /backup/photos
cargo run -p omnicopy-cli --release -- test ./photos
cargo run -p omnicopy-cli --release -- save-hashes ./photos -o photos.sha256
cargo run -p omnicopy-cli --release -- verify photos.sha256 -t /backup/photos
```

Exit codes: `0` success, `2` completed with errors, `1` fatal, `3` cancelled,
`4` database busy.

Pick a source folder with **Source** and a target folder with **Target**, then
press **Start**. Toggle **Verify** before Start to choose whether the copied
bytes are read back and compared. The database lives in the OS data directory.

## Tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

What the automated suite pins: atomic copy and cancel, path-traversal
rejection, incoming name collisions, all five hashers against known vectors,
pause/stop/skip, post-copy verification, a 120-file end-to-end tree, and the
virtualized range math. The manual acceptance checklist is
[`docs/manual-test-m1.md`](docs/manual-test-m1.md),
[`docs/manual-test-m2.md`](docs/manual-test-m2.md),
[`docs/manual-test-m3.md`](docs/manual-test-m3.md) and
[`docs/manual-test-m4.md`](docs/manual-test-m4.md) and
[`docs/manual-test-m5.md`](docs/manual-test-m5.md).

## How it works

1. The scanner maps each source root into the target and renames incoming
   collisions (`a.txt` → `a (2).txt`).
2. Workers stream 1 MiB chunks into `<name>.omnicopy.part`, hashing while
   reading.
3. The part is flushed, synced and timestamped, then renamed into place only
   after the full write.
4. With Verify on, the target is read back and compared before the row becomes
   `verified`; a mismatch is a first-class state with both hashes.
5. SQLite records tasks and entries; the GUI polls engine events at 10 Hz and
   builds only the visible file-list rows.

## Roadmap

- **M0–M5 done:** workspace, CI, store, scanner, threaded engine, iced shell,
  copy/verify, queue, history, restart resume, preferences, instance lock,
  conflicts, retry, reports, test mode, checksum files, CLI, multi-target,
  on-finish, favorites, Target/Status/Log tabs.
- **M6:** compact mode polish, packaging and the first public release.
- **M7:** Windows shell integration, VSS/ADS/ACL, tray. LocalSend is explicitly
  out of scope.

## Built with AI

This repository is also a portfolio piece about AI-assisted software
development. The recon map, design document and task-by-task plan live in
`replica/` and `docs/superpowers/`; the commit history follows that plan, one
test-driven task at a time.

## License

MIT OR Apache-2.0. OmniCopy is an independent project, not affiliated with
TeraCopy or Code Sector.
