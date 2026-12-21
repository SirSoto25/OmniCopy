# OmniCopy v0.1.2

Quality-of-life release focused on file-list readability and live transfer
feedback.

## Highlights

- **New look**: Slate Studio layout with a Tokyo Night dark theme and an
  adapted Tokyo Night Day light theme. The toolbar, sidebar, cards, buttons
  and progress bars were reorganised; theme follows the system and can be
  toggled and persisted from the top bar.
- **Readable file list**: columns can be resized by dragging the header
  dividers (double-click a divider or use Reset columns to restore defaults).
  Long paths and hashes are truncated with an ellipsis instead of overlapping.
  Selecting a row shows the full source and target hashes.
- **Verification feedback**: files verified successfully show a green
  `✓ verified` status, a tinted row and a green target hash.
- **Live per-file progress**: one progress bar per active worker shows the file
  name, bytes copied, percentage and transfer speed, alongside the overall task
  progress bar. The number of bars follows the configured thread count.
- **Auto-scroll**: the file list follows the file currently being copied or
  moved. Manual scrolling pauses it; the Follow current file checkbox resumes
  it.
- **Copy or move**: a toolbar selector switches new tasks between copy and
  move.

## Verified

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace` pass on Linux; CI also runs Windows.
- The headless manual check script passes against the installed Linux release.

## Known limits

- Column widths are kept for the current session only.
- CLI `move` remains unsupported (the GUI supports move).
- The Windows Explorer shell extension, VSS/ADS/ACL, tray icon, localization,
  ignore lists and clone/rescan are M7.

## Thanks

OmniCopy is an independent, clean-room rebuild inspired by TeraCopy's workflow.
It is not affiliated with TeraCopy or Code Sector.
