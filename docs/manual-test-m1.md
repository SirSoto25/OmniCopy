# M1 manual checklist (Linux + Windows)

M1 is the vertical slice: copy one source tree to one target, with verification.
Run it with a folder of at least 5 GB.

## Setup

```bash
cargo run -p omnicopy-gui --release
```

Pick a source folder with **Source** and a target folder with **Target**.
Toggle **Verify** before pressing **Start** if you want a different default.

## Checks

- [ ] The scan is visible, and stopping during the scan copies nothing.
- [ ] Progress, speed, ETA, byte counters and file counters move.
- [ ] Pause stops byte movement; Resume continues the same task.
- [ ] Skip marks the current file skipped and the next file starts.
- [ ] Stop leaves no `*.omnicopy.part` file and no truncated destination file.
- [ ] An existing destination file keeps its old bytes until the new copy is complete.
- [ ] Verify produces `Verified` rows with matching source/target hashes.
- [ ] Two source files with the same name produce `a.txt` and `a (2).txt`, not a silent overwrite.
- [ ] `kill -9` mid-copy: the destination has no file that looks complete; a part file may remain (M2 cleans stale parts).
- [ ] 100k fake rows scroll smoothly: `OMNICOPY_FAKE_ROWS=100000 cargo run -p omnicopy-gui --release`.
- [ ] No panics, no unwrap on IO errors, no admin rights required.
- [ ] Closing and reopening the app does not corrupt the database.

## What M1 does not do yet

Move, queue beyond one task, the conflict dialog (existing targets are
overwritten), retry, history browser, reports, CLI, compact mode, preferences.
Those are M2–M6 in `docs/superpowers/plans/`.
