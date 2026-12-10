# M4 manual checklist (Linux + Windows)

M4 adds read-only testing, checksum files and the CLI.

## Test mode

- [ ] Pick a source, press **Test**: no target is written and every file becomes `Tested` with a hash.
- [ ] Test a USB stick with a bad sector: the bad file is an error and the rest complete.
- [ ] `omnicopy test <dir>` exits 0 on a readable tree.

## Verify

- [ ] Copy a tree, modify a target file, press **Verify**: the row becomes `Mismatch` and the source hash is shown.
- [ ] Restore the file and verify again: all rows `Verified`.

## Checksum files

- [ ] Save checksums as `.sha256`, `.md5`, `.sha1`, `.blake3` and `.sfv`; each file lists `<hash>  <path>`.
- [ ] `sha256sum -c checksums.sha256` accepts the generated file on Linux.
- [ ] Verify a checksum file after corruption: the banner reports `1 mismatched`.
- [ ] Verify it after restoring: `0 mismatched`.
- [ ] An invalid checksum file reports `invalid checksum file`, not a crash.

## CLI

- [ ] `omnicopy copy SRC DST` copies and exits 0.
- [ ] `omnicopy copy SRC DST --json` prints one JSON object per line and ends with `"TaskFinished"`.
- [ ] A partial failure exits 2, a fatal error exits 1.
- [ ] Two CLI processes at once: the second exits 4.
- [ ] `omnicopy --help` lists `copy`, `move` (reported unsupported), `test`, `verify`, `save-hashes`.
- [ ] The CLI runs with no display (`DISPLAY` unset).

## Not in M4

Move, clipboard verification wiring in the GUI (the engine path exists), settings import/export.
