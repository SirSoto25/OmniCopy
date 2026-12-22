# Changelog

All notable changes to OmniCopy are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/).

## [0.1.4] - 2026-12-22

### Fixed

- File list header no longer stretches vertically, removing the large empty gaps
  above and below the column headers.
- Sidebar source/target paths are clipped with ellipsis so the Change button
  stays inside the New transfer card.

## [0.1.3] - 2026-12-21

### Changed

- Removed duplicate Verify and Start controls from the top bar and operation
  panel; the single Verify after copy checkbox and Start button live in the
  New transfer card.

## [0.1.2] - 2026-12-21

### Added

- Redesigned Slate Studio GUI layout with Tokyo Night dark and adapted Tokyo
  Night Day light themes; follows the system theme and supports a persisted
  light/dark toggle.
- Resizable file-list columns with ellipsis truncation and full hashes in the
  selected-file panel; verified rows, hashes and status are highlighted in
  green.
- Per-worker progress bars (file name, bytes, percentage and speed) and
  aggregate speed feedback, driven by worker-tagged progress events.
- File-list auto-scroll that follows the current file and pauses when the user
  scrolls manually, with a toggle to resume it.
- Copy/Move selector in the GUI toolbar.

### Fixed

- Hash columns in the file list no longer overlap or squeeze the Path column.

## [0.1.1] - 2026-12-12

### Fixed

- `omnicopy --version` and `--help` exited with status 1; they now print and exit 0.
- The documented desktop launcher used a bare `Exec=` that some launchers could not
  resolve against a restricted `PATH`; the install guide now uses the absolute path
  and explains the "program not found" failure.

### Added

- A headless manual-check script (`docs/manual-run-2026-12-11.sh`, 23 checks).

## [0.1.0] - 2026-12-11

First public release.

### Added

- Copy, move and test with a sequential queue, pause, resume, stop and skip.
- Atomic `part` + `rename` writes and an atomic no-replace rename for free names.
- Hash verification with CRC32, MD5, SHA1, SHA256 and BLAKE3, computed while copying.
- Restart recovery: interrupted tasks return paused, copied files are skipped.
- The 12 documented destination-conflict policies with apply-to-all and unattended skip.
- Multi-target copies with per-target state and a `partial` outcome, plus safe move.
- Retry failed and skipped files.
- HTML, CSV and TXT reports.
- Checksum files (`.md5`, `.sha1`, `.sha256`, `.blake3`, `.sfv`) and verification.
- A headless `omnicopy` CLI with documented exit codes and `--json`.
- Task history, favorites, recents and Target/Status/Log/About tabs.
- On-finish actions and a single-instance database lock.

### Known limits

- Manual acceptance checklists in `docs/manual-test-m*.md` are the gate for
  marking the feature matrix complete.
- Device-loss auto-pause, the Explorer shell extension, VSS/ADS/ACL, the tray
  icon, localization, ignore lists and clone/rescan are planned for M7.
- The CLI does not support `move` yet.
