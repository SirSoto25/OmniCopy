# Fix list for v0.1.2 (found during the 200 GB Linux test)

Status: implemented in v0.1.2.

## 1. File list hashes overflow their columns

- Screenshot: `Source hash` / `Target hash` are fixed at 220 px, but a 64-char
  SHA-256 at size 11 is wider; the text spills into the next column and the
  `Path` column (Length::Fill) gets squeezed.
- Planned solution (agreed with the user):
  - User-resizable columns (drag handles on the header separators, minimum
    widths, Path takes the remaining space, double-click restores defaults).
  - Truncate cell text with a trailing ellipsis when it exceeds the column
    width (iced 0.14 has no native ellipsis, so truncate by measured/estimated
    width and clip the cell as a safety net).
  - Header and rows share the same column widths.
  - Full hash remains available when the row is selected / in a tooltip.
  - Optionally persist column widths in `Preferences` (`#[serde(default)]` to
    keep existing `preferences.json` valid).

## 2. Second progress bar: current-file copy/move progress

- Currently both progress bars show the same task-level progress
  (`task.progress`), so there is no feedback on the file currently being
  copied/moved, unlike TeraCopy.
- Planned solution (refined with the user):
  - Expose per-worker progress from the core engine (worker index, current
    entry/file name, bytes written for the active file / its size), including
    move operations.
  - Render one progress bar per file currently being copied or moved, i.e. one
    per active worker thread. The maximum number of bars comes from the
    configured thread count in preferences; idle workers show as waiting/empty.
  - Keep an overall task progress bar alongside the per-file bars.
  - Each bar also shows the current transfer speed (per worker/current file),
    and the overall bar shows the aggregate speed, so there is continuous
    speed feedback. The core must emit per-worker speed as well as the task
    aggregate.
  - The core engine must tag progress events with the worker/thread index so
    the GUI can update each bar independently.

## 3. File list auto-scroll

- The file list should automatically scroll to follow the files as they are
  being processed (advance to the current entry as the copy/move progresses).
- Planned solution:
  - Track the current/most recently started entry and drive the virtual list
    scroll offset to keep it visible.
  - Suspend auto-scroll if the user scrolls manually, and offer a way to
    resume it (e.g. scrolling back to the current file or a toggle/button).
  - Reuse the existing virtual list (`file_scroll_y` / `visible_range`) so it
    stays cheap with very large tasks.

## 4. Copy / Move selector in the GUI

- Add a visible option (button toggle or dropdown) in the GUI to choose whether
  the task copies or moves the files.
- The core model already has `Operation::Copy` and `Operation::Move`; wire the
  GUI selection into the task creation request and make sure the CLI/GUI
  wording and confirmation (for destructive moves) stay clear.
