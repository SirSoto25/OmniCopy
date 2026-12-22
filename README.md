# OmniCopy

Fast, verifiable file copy for Linux, Windows and macOS, written in Rust.

OmniCopy is a clean-room rebuild of the workflow TeraCopy made popular: a queue
of transfers, live speed and ETA, per-file status, hash verification, conflict
handling and recovery that does not give up on the first bad file. It is not
affiliated with, endorsed by, or shipped with anything from Code Sector.

## Install

Download the latest stable build from
[GitHub Releases](https://github.com/SirSoto25/OmniCopy/releases/latest).
Rolling Windows and macOS builds from `main` are also published as prereleases
under the tags [`windows-latest`](https://github.com/SirSoto25/OmniCopy/releases/tag/windows-latest)
and [`macos-latest`](https://github.com/SirSoto25/OmniCopy/releases/tag/macos-latest).

**Linux** — download `omnicopy-<version>-x86_64-unknown-linux-gnu.tar.gz`,
extract it, and run `bin/omnicopy-gui`. Copy `share/applications/omnicopy.desktop`
and the icon into `~/.local/share` to get a launcher. The CLI is `bin/omnicopy`.

**Windows** — download `omnicopy-<version>-x86_64-pc-windows-msvc.zip` from
Releases (or the `windows-latest` prerelease), extract it anywhere, and run
`omnicopy-gui.exe`. No installer and no admin rights are needed. SmartScreen
may warn about a new unsigned binary; choose "More info → Run anyway".

**macOS** — download `omnicopy-<version>-universal-apple-darwin.tar.gz` (Apple
Silicon + Intel universal binary), extract it, and run `bin/omnicopy-gui`. The
binary is unsigned: on first launch Gatekeeper may block it. Open System
Settings → Privacy & Security and choose **Open Anyway**, or remove quarantine
with `xattr -dr com.apple.quarantine omnicopy-<version>-universal-apple-darwin`
before launching. The CLI is `bin/omnicopy`.

**From source**

```bash
cargo build --release
./target/release/omnicopy-gui
```

`docs/install.md` has the details.

## Quick start

1. Pick a source with **Source** and one or more targets with **Target**.
2. Press **Start**. The task is queued and runs one at a time.
3. Watch progress, speed, ETA and per-file status. Pause, skip or stop at any time.
4. Press **Verify** to re-check a destination, or **Test** to read sources without writing.

## What it does

- **Queue** — several operations run one after another; add while one runs.
- **Safe copies** — every file is written to a `.part` file, synced, then renamed
  atomically; a cancelled copy never leaves a truncated destination.
- **Verification** — SHA-256 by default, plus CRC32, MD5, SHA1 and BLAKE3; hashes
  are computed while copying, and the target is re-read for comparison.
- **Resume** — close the app mid-copy and reopen it: the task returns paused,
  copied files are skipped, and the queue continues in order.
- **Conflicts** — the 12 documented policies (overwrite, skip, keep both,
  overwrite older/smaller/different size, rename incoming/target/older/different
  time), plus apply-to-all and unattended skip.
- **Multi-target** — copy to several destinations at once, with per-target status
  and a `partial` result when one target fails.
- **Retry** — re-copy only failed or skipped files without touching verified ones.
- **Reports** — export HTML, CSV or TXT with per-file status, hashes and errors.
- **Checksums** — save and validate `.md5`, `.sha1`, `.sha256`, `.blake3` and
  `.sfv` files (GNU-compatible); verify a hash from the clipboard.
- **Favorites and tabs** — recents and saved targets, plus Target/Status/Log views.
- **On finish** — keep the app open, close it, shut down, sleep or hibernate.
- **CLI** — the same engine, headless.

## CLI

```bash
omnicopy copy ./photos /backup/photos
omnicopy copy ./photos /backup/photos --hash blake3 --threads 8
omnicopy test ./photos
omnicopy save-hashes ./photos -o photos.sha256
omnicopy verify photos.sha256 -t /backup/photos
omnicopy copy ./photos /backup/photos --json
```

| Exit code | Meaning |
| --- | --- |
| 0 | success |
| 1 | fatal error |
| 2 | completed with errors |
| 3 | cancelled |
| 4 | database busy (another instance is running) |

Switches: `--skip-all`, `--overwrite-all`, `--overwrite-older`,
`--overwrite-diff-size`, `--rename-copied`, `--rename-destination`,
`--no-verify`, `--hash <algo>`, `--threads N`, `--json`. `move` is accepted but
reports itself unsupported until the CLI move ships.

## How it works

1. The scanner maps each source root into every target and renames incoming
   collisions (`a.txt` → `a (2).txt`).
2. Workers stream chunks into `<name>.omnicopy.part`, hashing while reading.
3. The part is flushed, synced and timestamped, then renamed into place; a
   renamed into a free name uses an atomic no-replace rename.
4. With Verify on, each target is read back and compared; a mismatch is a
   first-class state with both hashes.
5. SQLite (WAL) records tasks, entries, per-target state, queue order, history
   and favorites. The GUI polls engine events at 10 Hz and renders only the
   visible file-list rows.

## Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

What the automated suite pins includes atomic copy and cancel, path-traversal
rejection, five hashers, pause/stop/skip, conflicts and apply-to-all,
multi-target and move safety, restart resume, checksum round trips, the CLI
contracts and the tab math. Manual acceptance lives in
[`docs/manual-test-m1.md`](docs/manual-test-m1.md),
[`docs/manual-test-m2.md`](docs/manual-test-m2.md),
[`docs/manual-test-m3.md`](docs/manual-test-m3.md),
[`docs/manual-test-m4.md`](docs/manual-test-m4.md) and
[`docs/manual-test-m5.md`](docs/manual-test-m5.md).

The manual checklists are the gate for marking a row `clone=yes` in
`replica/features.csv`.

## Roadmap

- **M0–M5 done:** engine, queue, history, resume, preferences, conflicts, retry,
  reports, test/verify, checksums, CLI, multi-target, on-finish, favorites, tabs.
- **M6:** packaging and the first public release (this milestone).
- **M7:** Windows Explorer shell extension, VSS/ADS/ACL, tray icon,
  localization, ignore lists, clone/rescan. LocalSend is explicitly out of scope.
- Device-loss auto-pause is not implemented yet; an unplugged drive makes the
  affected files fail and the task report errors.

## Built with AI

This repository is also a portfolio piece about AI-assisted software
development. The recon map, design document and task-by-task plans live in
`replica/` and `docs/superpowers/`; the commit history follows those plans, one
test-driven task at a time, with an independent review before each merge.

## License

MIT OR Apache-2.0. OmniCopy is an independent project, not affiliated with
TeraCopy or Code Sector.
