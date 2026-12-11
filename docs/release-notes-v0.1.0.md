# OmniCopy v0.1.0

First public release: fast, verifiable file copy for Linux and Windows.

## Highlights

- Queue, pause, resume, stop and skip, with restart recovery that never recopies
  a file it already verified.
- Atomic writes (`part` + `rename`) and an atomic no-replace rename for
  conflict keeps.
- SHA-256 verification by default, and CRC32, MD5, SHA1 and BLAKE3 in the
  engine, computed while copying.
- The 12 documented conflict policies, apply-to-all and unattended skip.
- Multi-target copies with per-target state and safe multi-target moves.
- Retry failed files, export HTML/CSV/TXT reports, save and verify checksum
  files, and a headless CLI with documented exit codes.

## Install

**Linux:** download `omnicopy-0.1.0-x86_64-unknown-linux-gnu.tar.gz`, extract,
and run `bin/omnicopy-gui`.

**Windows:** download `omnicopy-0.1.0-x86_64-pc-windows-msvc.zip`, extract, and
run `omnicopy-gui.exe`. No admin rights are required.

See `docs/install.md` for the desktop entry and PATH setup.

## Verification status

The automated suite is green on Linux and Windows CI. The manual checklists in
`docs/manual-test-m1.md` through `docs/manual-test-m5.md` define what a human
must confirm on real hardware; `replica/features.csv` marks a row complete only
after that check.

## Known limits

- Device-loss auto-pause is not implemented; an unplugged drive fails the
  affected files and the task reports errors.
- The Windows Explorer shell extension, VSS/ADS/ACL, tray icon, localization,
  ignore lists and clone/rescan are M7.
- The CLI does not support `move` yet.
- The binary is unsigned; check the release checksums before running it.

## Thanks

OmniCopy is an independent, clean-room rebuild inspired by TeraCopy's workflow.
It is not affiliated with TeraCopy or Code Sector.
