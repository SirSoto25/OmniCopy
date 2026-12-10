# Recon map: TeraCopy 4 (Windows desktop)

Scope: the whole product as documented publicly in Dec 2026 — copy/move engine,
queue, verification, conflict handling, history, reports, CLI and shell
integration. Rebuilt cross-platform (Linux + Windows) as **OmniCopy**, in phases.
For: the user's own daily use and a public GitHub/LinkedIn portfolio project.
Date: 2026-12-10

Method: public sources only (product site, help center, changelog, blog,
public screenshots). No account, no binary, no source code, no network
inspection. Screenshots live in `replica/screens/` and are reference only —
they never ship in the clone.

## Sources

| # | source | URL | notes |
| --- | --- | --- | --- |
| 1 | product page | https://codesector.com/teracopy | positioning, feature matrix, screenshots |
| 2 | purchase page | https://codesector.com/purchase | Pro/Business licensing, $49.95, one-time |
| 3 | help center root | https://support.codesector.com/en/collections/7795575-teracopy-for-windows | 36 articles, the best feature list |
| 4 | user interface collection | https://support.codesector.com/en/collections/7795577-user-interface | 12 articles: main screen, toolbar, sidebar, panels, tabs, dialogs |
| 5 | user manual collection | https://support.codesector.com/en/collections/7795576-user-manual | copy/verify, test, ignore lists, config, CLI, symlinks |
| 6 | changelog | https://ideas.codesector.com/changelog | TeraCopy 4 features and bug history |
| 7 | TeraCopy 4 blog post | https://blog.codesector.com/2026/06/20/teracopy-4/ | what changed since 3.17 |
| 8 | command line article | https://support.codesector.com/en/articles/8789945-teracopy-command-line | operations and switches |
| 9 | options tab | https://support.codesector.com/en/articles/9905589-options-tab | metadata, hash, buffers, threads |
| 10 | file replace dialog | https://support.codesector.com/en/articles/8789948-file-replace-dialog | all 11 conflict policies |
| 11 | symlink handling | https://support.codesector.com/en/articles/9962863-handling-of-soft-and-hard-symbolic-links | link policy |
| 12 | configuration files | https://support.codesector.com/en/articles/8789940-configuration-files | `Options.ini`, `PasteMenu.ini` |
| 13 | reference screenshots | `replica/screens/` | main, sidebar, progress, file list, replace, status, log, drag-drop |

## Core loop

Pick files and a destination, watch a fast transfer with per-file progress, then
trust that what landed is byte-identical because every file was hash-verified.

## Screens

| ID | screen | route / how to reach | purpose | key components | states seen |
| --- | --- | --- | --- | --- | --- |
| S01 | Main window | app start, tray, Explorer verb, CLI | configure, run and review operations | title-bar toolbar, sidebar, operation panel, tab bar, file list | empty, idle/filled, running, paused, done, error, compact |
| S02 | Sidebar | always visible in full mode | list running and past tasks; switch between them | task item (state icon, title+%, bar, source+size, target+size) | running, queued, paused, done, failed, history |
| S03 | Compact mode | toolbar sidebar toggle | minimal always-on-top progress window | title bar, source/target, %, speed, speed area, pause/stop, verify/unattended, thread badges | running, paused, done, error |
| S04 | Progress panel | during a transfer, top of main window | live transfer control | source row + per-file bar, target row + bar, Pause/Skip/Stop, Unattended, Verify, counters, ETA, speed | running, paused, verifying, done, error |
| S05 | File list tab | default tab | the operation log: one row per file | checkbox, status icon, path, error subline, source hash, target hash, size, footer stats | pending, copied, tested, verified, moved, skipped, error, scan error, deleted, hash mismatch |
| S06 | Target tab | tab | choose destination(s), favorites, recents | path input, add-target, favorites list, recents list, open folders | idle, multi-target (`\|`), invalid path (red), missing path (auto-create) |
| S07 | Options tab | tab | per-operation metadata, hash, I/O tuning | Data/Timestamps/Attributes/Streams/ACL/Owner/Audit toggles, collision policy, hash algo, buffer size/count, threads | defaults, custom |
| S08 | Status tab | tab during/after transfer | per-file progress + task summary | per-file progress rows, summary table, elapsed, average speed, disk type/fs/free space | running, done, error |
| S09 | Log tab | tab | performance analysis and run history | speed graph (hover), run list, log text | running, done, multiple runs |
| S10 | File replace dialog | a collision during copy/move | decide what happens to an existing target | two file cards (thumbnail, name, path, date, size), Overwrite / Overwrite all / Skip / Skip all / Keep both, 6 "apply to all" policies | modal, auto-skip after `ButtonTimer` |
| S11 | Drag & drop confirmation | Explorer drag/drop or Ctrl+C/V | choose the handler for a paste | source→target header, handler list (Explorer, OmniCopy, 7-Zip, WinRAR), remember choice | first run, configured |
| S12 | Preferences | toolbar gear | global defaults | on-top, free-space check, retries, sound, history retention, theme, buffers, threads, hash, on-finish | defaults, custom |
| S13 | About / license | toolbar info | version, license, updates | version, build, license key entry, check updates | registered, trial |
| S14 | Checksum tools | file-list checksum button / Verify button | save, import or compare checksums | algorithm picker, save-to source/target, verify file/clipboard, result toast | idle, match, mismatch |

## Flows

```
F01 Copy files and verify them
    S11 (choose OmniCopy) -> S01 filled -> S04 running -> S05 statuses -> S09 log -> S01 done
    happy path clicks: 5 (select, Ctrl+C, Ctrl+V, choose handler, Copy)
    edge: same-name target, disk full, source disappears, bad sector, hash mismatch,
          destination on a slow network share, cancel mid-file, app killed mid-transfer

F02 Move files with conflict policy
    S01 -> S10 -> S04 -> S01 done
    happy path clicks: 5
    edge: same-volume fast rename, cross-volume copy+delete, merge folders,
          overwrite older/smaller/different-size, keep both

F03 Queue several operations
    S01 -> add task 1 -> add task 2 -> add task 3 -> queue runs sequentially -> sidebar shows progress
    happy path clicks: 3 per added task
    edge: pause one, cancel queued, reorder, app restart with queued tasks

F04 Recover from a copy error
    S04 -> error on file -> transfer continues -> S05 error row -> Retry failed -> S04 verify
    happy path clicks: 3 (skip auto, fix cause, Retry)
    edge: device unplugged and reconnected, permission denied, path too long,
          target deleted under us, retry limit reached

F05 Test files (read-only integrity)
    S01 -> Source add -> Test -> hashes calculated -> Save hash
    happy path clicks: 4
    edge: unreadable sector, huge file, no target needed, save to source

F06 Verify a destination later
    S05/S01 -> Verify -> read target -> compare with stored source hashes -> double check
    happy path clicks: 2
    edge: source device absent, timestamps changed but content same, hash mismatch

F07 Pause, stop, restart, resume
    S04 -> Pause -> app close -> reopen -> history -> last list -> Copy -> continues remaining files
    happy path clicks: 4
    edge: stop during verification, restart while queue active, partial files left behind

F08 Save and validate checksum files
    S05 checksum menu -> pick algorithm -> save to source/target -> later Verify checksum file
    happy path clicks: 4
    edge: mixed algorithms, relative paths, CRLF vs LF checksum files, missing file in list

F09 Export a report
    S05 Menu -> Print/Export -> destination -> scope -> HTML/CSV/TXT
    happy path clicks: 5
    edge: export only failed, export to read-only target, open folder afterwards

F10 Back up to multiple targets
    S06 -> add second target with `|` -> Copy -> both writes verified
    happy path clicks: 4
    edge: one target fails, one slower, free space differs

F11 Ignore unwanted files
    S05 Filter -> Ignore list -> files greyed out -> Copy skips them
    happy path clicks: 3
    edge: auto-apply every operation, edit list, extension/folder rules

F12 On-finish action
    toolbar On finish -> pick close/keep/shutdown/sleep/hibernate -> complete
    happy path clicks: 2
    edge: errors present, user cancels shutdown, laptop on battery

F13 Clone & rescan
    sidebar/toolbar -> clone -> rescan source -> Copy again
    happy path clicks: 3
    edge: source gone, new files added, target changed

F14 Browse and clear history
    toolbar clock -> keep 1 day/1 week -> select old task -> clear all
    happy path clicks: 3
    edge: history DB locked, task still running, retention purge

F15 Command line operation
    omnicopy copy SRC DST /OverwriteOlder /Close
    happy path clicks: 1
    edge: exit codes, headless/no window, path list file, UNC paths, spaces
```

## Components

| component | variants | states | used on |
| --- | --- | --- | --- |
| Title-bar toolbar | full, compact | default, disabled, active | S01, S03 |
| Icon button | 16/20 px, with tooltip | default, hover, pressed, disabled, badge | all |
| Task item (sidebar) | running, history, queued | active, hover, progress, error, done | S02 |
| Operation row | source, target | idle, running, paused, done, error | S04 |
| Progress bar | linear thin, linear thick, file-row | 0–100, indeterminate, error | S02–S08 |
| Action button | primary (Copy/Move), secondary, danger, ghost | default, hover, pressed, disabled, loading | S01, S04, S10 |
| Checkbox | Verify, Unattended, toggles | off, on, disabled | S04, S07 |
| Tab bar | 5 tabs | active, hover, badge | S01 |
| File table | virtualized rows | pending, copied, tested, verified, moved, skipped, error, scan error, deleted | S05, S08 |
| Status icon | 10 states | see file table | S02, S05, S08 |
| Hash label | source, target | empty, computed, match, mismatch | S05 |
| Speed graph | area chart, hover crosshair | live, paused, historical run | S03, S09 |
| Circular thread badge | 2–N | running (count), idle | S03, S04 |
| Conflict card | incoming, existing | newer, older, same size, different size | S10 |
| Conflict action tile | 5 primary | default, hover, selected | S10 |
| Path input | single, multi-target `\|`, invalid | idle, focused, invalid (red), auto-created | S06 |
| Filter dropdown | all items, hide ignored, source states, target states | closed, open | S05 |
| Modal | conflict, drop confirmation, about | open, closing | S10, S11, S13 |
| Toast/banner | info, warning, error | auto-dismiss | all |
| Empty state | no source, no history, no target | — | S01, S02, S06 |

## Inferred data model

```
Task (operation)
  id, kind (copy | move | test | verify | delete), state (queued | running |
  paused | stopping | verifying | done | failed | cancelled), source_paths,
  target_paths[], options_json, created_at, started_at, finished_at,
  totals(files, folders, bytes), stats(current_speed, avg_speed, eta, elapsed),
  parent_task_id (clone), history_expires_at
  evidence: S02 entries, S04 counters, S05 rows, F03, F07, F13, changelog (queue/history)
  confidence: high

FileEntry
  id, task_id, source_path, target_paths[], relative_path, size, attributes,
  created_at, modified_at, status (pending | reading | writing | copied | tested |
  verified | moved | skipped | error | deleted), source_hash, target_hashes[],
  error_kind, error_message, attempts, ignored, selected
  evidence: S05 columns and icons, S08 per-file rows, F04, F06
  confidence: high

Target
  path, volume_id, fs_type (NTFS | ext4 | exFAT | SMB | ...), free_bytes,
  is_favorite, is_recent, last_used_at
  evidence: S06, S08 disk info, F10
  confidence: high

IgnoreList
  id, name, patterns[] (name | extension | folder), built_in, auto_apply
  evidence: help "Using Ignore Lists", S07 filter menu, F11
  confidence: high

ChecksumFile
  algorithm, entries[{relative_path, hash}], created_at, source_root
  evidence: S14, F08, help "Generate and verify checksum files"
  confidence: medium

Report
  task_id, format (html | csv | txt), scope (all | filtered), destination,
  created_at
  evidence: S05 export menu, F09
  confidence: high

Preference
  key, value (on_top, check_free_space, retries_max, button_timer, sound,
  history_days, theme, buffer_bytes, buffer_count, threads, hash_algorithm,
  collision_policy, on_finish)
  evidence: S07, S12, `Options.ini` doc, F12
  confidence: high

Run (log)
  task_id, run_index, started_at, speed_samples[], log_lines[]
  evidence: S09 runs + graph + log
  confidence: medium
```

Relationships: Task 1-n FileEntry; Task 1-n Target; Task n-n IgnoreList;
Task 1-1 Report; Task 1-n Run; Preference is global.

## Feature matrix

See `features.csv`. Must: 46, should: 38, could: 21, skip: 11.

## Out of scope (cannot or should not be cloned)

- TeraCopy's name, logo, icons, UI skin, copy text, installer, license keys and
  paid licensing model. The clone ships under a new brand and an open licence.
- TeraCopy's source code, binaries, private APIs, telemetry and bug-upload
  infrastructure. Clean-room rebuild only.
- Replacing the Windows Explorer copy/move handler and the shell context menu in
  v1: it is a COM shell extension, Windows-only, and a project of its own.
  Phase 3, behind a Windows-only crate.
- Volume Shadow Copy for locked files, NTFS ACL/owner/audit and alternate data
  streams in v1: Windows-only and privileged. Phase 3 with explicit admin mode.
- macOS (TeraCopy for Mac exists): not in this scope.
- macOS SMB quirks, FAT/exFAT-specific timestamp bugs: only if they reproduce on
  our targets.
- LocalSend receiving: excluded by the owner. TeraCopy 4 added it; this product
  will not have it.

## Size

Screens 14, flows 16, entities 8. Hard parts: multi-threaded engine with
cooperative pause/cancel and on-the-fly hashing; crash-safe persisted queue and
file-level resume; the 11-policy conflict engine; cross-platform metadata and
symlink semantics; Windows shell/VSS/ADS; 10 Gbps throughput and a file table
that stays smooth at 100k rows.

Size: **L** for the cross-platform core + GUI + verification + queue + reports
(a quarter of focused work). **XL** if full Windows parity (shell handler, VSS,
ADS, ACL) is included in the same release.

Next step: `/replica-architect`.
