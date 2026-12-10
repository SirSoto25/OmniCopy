# OmniCopy

Fast, verifiable file copy for Linux and Windows, rebuilt from scratch in Rust.

OmniCopy is a clean-room rebuild of the workflow TeraCopy made popular: a queue
of transfers, live speed and ETA, per-file status, hash verification, and
recovery that does not give up on the first bad file. It is not affiliated
with, endorsed by, or shipped with anything from Code Sector.

## Status

**M1 vertical slice** — copy one source tree to one target with:

- a cancellable scan;
- live progress, speed, ETA and file counters;
- pause, resume, stop and skip;
- atomic `part` + `rename` writes, so a cancelled copy never leaves a truncated
  destination file;
- SHA-256 verification by default, with CRC32, MD5, SHA1, SHA256 and BLAKE3 in
  the engine;
- a virtualized file list that stays bounded at 100k rows;
- SQLite persistence (WAL) for tasks, entries and per-target state.

Move, queue, the conflict dialog, history browser, reports, CLI and compact mode
are on the M2–M6 roadmap. The full 116-feature parity matrix is in
`replica/features.csv`.

## Run

```bash
cargo run -p omnicopy-gui --release
```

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
[`docs/manual-test-m1.md`](docs/manual-test-m1.md).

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

- **M0/M1 done:** workspace, CI, SQLite store, scanner, threaded engine, iced
  shell, copy and verification.
- **M2:** sequential queue, history browsing, restart resume, preferences.
- **M3:** conflict dialog and all policies, retry, error recovery, reports.
- **M4:** test mode, checksum files, CLI.
- **M5:** target/status/log tabs, compact mode, favorites, on-finish actions.
- **M6:** packaging and the first public release.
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
