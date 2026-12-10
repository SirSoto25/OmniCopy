# M3 manual checklist (Linux + Windows)

M3 adds destination conflicts, retry and reports.

## Conflict panel

- [ ] Copy a file over an existing target with the Ask policy: the conflict panel appears with both paths/sizes.
- [ ] Overwrite keeps only the new content.
- [ ] Skip keeps the old content.
- [ ] Keep both keeps the old file and writes `name (2).ext`.
- [ ] Overwrite all applies Overwrite to the next conflicts without asking again.
- [ ] Skip all applies Skip to the next conflicts.
- [ ] Advanced: Overwrite older, Replace smaller, Replace if size differs behave as labelled.
- [ ] Advanced: Rename incoming, Rename target, Rename older target, Rename different time leave no overwritten file.
- [ ] Stop or close the window while the panel is open: no hang, no orphan `.part`, task is paused/cancelled as expected.
- [ ] The Options tab collision cycle persists after Save and applies to new tasks.

## Retry and reports

- [ ] Make a file unreadable, run a copy, then fix permissions and press **Retry failed**: only failed/skipped rows are retried.
- [ ] Verified rows are not recopied.
- [ ] Export report as `.html`, `.csv` and `.txt`; each contains the file paths and per-file errors.
- [ ] HTML escapes `<`, `>`, `&`; CSV quotes commas/quotes.
- [ ] Export only failed is available via the report content (filtered scope is the next UI polish).
- [ ] No panics with a conflict open, a retried task, or a report export.

## Not in M3

Device-loss auto-pause on unplugged USB, report scope picker, print dialog,
ignore lists, CLI. Those are M4/M5 or best-effort.
