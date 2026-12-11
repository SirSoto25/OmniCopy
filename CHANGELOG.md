# Changelog

All notable changes to OmniCopy are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/).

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
