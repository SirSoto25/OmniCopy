# OmniCopy — design

Status: awaiting approval
Date: 2026-12-10
Related: `replica/recon.md`, `replica/features.csv`, `replica/architecture.md`,
`replica/schema.sql`

## Intent and why

TeraCopy exists because Explorer's copy is opaque: no queue, no verification,
no recovery, no useful error. This project rebuilds those behaviours as a
cross-platform desktop app in Rust. It has two jobs:

1. A real daily driver on Linux and Windows: fast, verifiable, recoverable.
2. A public GitHub/LinkedIn portfolio piece that shows how a non-trivial Rust
   desktop app is designed, tested and shipped with AI assistance.

It is not a skin. The value is in the engine: hashing while copying, file-level
resume, conflict policies, retry and a queue that survives a crash.

## What success looks like

- Copy a 10 GB tree at near-disk speed with verification on; a single corrupt
  byte appears as a failed file with both hashes, never as success.
- Kill the app (or the machine) mid-copy; reopen it, see the task, press Copy
  and it finishes the remaining files. No half-written file reports as done.
- A 100,000-row file list scrolls and updates without freezing the UI.
- Linux and Windows 10/11 builds pass the same engine test suite in CI.
- A TeraCopy user can operate it without reading a manual: same information
  architecture, same mental model, original visual identity.
- The repo is presentable: README with demo, architecture, roadmap, CI badge,
  tagged releases, no copied assets.

## Goals

- Copy, move, test and verify files and folders, with a sequential queue.
- Hash on the fly; verify after copy; save and validate checksum files.
- Pause, stop, resume, skip, retry; continue past bad files.
- Handle name collisions with the full policy set, unattended mode included.
- Persist queue, history and file lists in SQLite; retain for 1 day or 1 week.
- Main window, sidebar, compact mode, five tabs, conflict dialog.
- CLI over the same core, with useful exit codes.
- Public, documented, tested, cross-platform.

## Non-goals (v1)

- Replacing the Explorer copy handler and the shell context menu (COM
  extension, Windows-only) — phase 3, separate crate.
- Volume Shadow Copy for locked files, NTFS ACL/owner/audit, alternate data
  streams — phase 3, Windows-only, admin mode.
- LocalSend receiving — excluded by the owner; it will not be built.
- The Explorer-level drag & drop handler-choice dialog (S11). v1 accepts drops
  onto its own window; choosing between Explorer and OmniCopy for every paste
  needs shell registration.
- Byte-range resume of a single file. Resume is at file granularity, like
  TeraCopy.
- macOS, mobile, cloud sync, accounts, telemetry, auto-update, license keys.
- TeraCopy's code, binaries, icons, logo, name, installer or UI copy.

## Anti-goals

- A polished progress bar over an unverified copy path.
- Copying TeraCopy's visual identity "so it feels familiar". Familiar layout,
  original brand.
- Windows-only code merged without a Linux CI run.
- Chasing 50 checksum variants before the core loop is trustworthy.
- Shipping a feature whose only test is "I tried it once by hand".

## Constraints and decisions already made

- **Language:** Rust. **GUI:** iced 0.14 (MIT). **Platforms:** Linux + Windows.
- **Delivery:** phased, core first; every phase shippable.
- **Research:** public sources only; reference screenshots never ship.
- **Repo:** public, README + roadmap + demo.
- **Name:** `OmniCopy` is the working name (folder name). Trademark/domain
  validation happens in `replica-brand` before launch; the code must not depend
  on the name.
- **License:** dual MIT OR Apache-2.0 (my call, standard for Rust, iced is MIT).
- **No admin privileges and no network in v1.**

## Approaches considered

**A. Workspace + custom threaded engine + iced + SQLite (chosen).**
File I/O is blocking, so a small worker pool of OS threads gives precise
control over pause/cancel, per-chunk progress and on-the-fly hashing. No async
runtime, fewer dependencies, one binary per platform. Cost: channels and
thread lifecycle are ours to get right, and every path needs tests.

**B. Tokio async engine.**
Attractive for network shares and future network features, but real file I/O
must run inside `spawn_blocking` anyway, pause/cancel needs cooperative checks
per chunk, and the runtime adds complexity to a v1 that has no network.
Rejected for v1; a future network feature can bring its own runtime.

**C. Off-the-shelf copy crates (`fs_extra`, `fs_kit`) + iced.**
Fastest first commit, but they expose no hooks for pause, per-chunk hashing,
conflict callbacks or retry, so the copy layer would be replaced before M2.
Rejected.

**D. Tauri / web UI.** Rejected by the user in favour of a native Rust UI.

## The design

### Product shape

Three surfaces, mirroring the reference:

1. **Main window** — title-bar toolbar (sidebar toggle, new list, clone & rescan,
   history, preferences, about, on-finish), left sidebar of tasks, operation
   panel (source/target rows, per-file progress, Pause/Skip/Stop, Verify and
   Unattended checkboxes), tab bar (File list, Target, Options, Status, Log).
2. **Compact mode** — the small always-on-top progress window with speed graph,
   counters and thread badges.
3. **Dialogs** — file replace (5 primary actions + 6 "apply to all" policies),
   preferences, about, checksum tools. Drops onto the window are accepted
   directly; the Explorer-level handler-choice dialog is phase 3.

The information architecture follows TeraCopy because that is the mental model
users bring. Colours, type, spacing, icons and copy are ours (see
`replica-design`).

### Engine

One engine thread owns the SQLite writer and the queue; N worker threads copy
files. Each worker processes one file at a time in chunks and publishes
counters. The queue runs one task at a time; a task fans out to N files
concurrently (configurable, default 4; no artificial Pro gate). `CopyOptions`
carries real engine settings: chunk size (64 KiB–8 MiB, default 1 MiB),
buffers per worker (1–4, default 2 = double buffering) and threads (1–16).

Enumeration is its own cancellable phase: `create_task` returns immediately with
a task in `scanning`, a worker walks the tree and emits `ScanProgress`, and the
queue never starts a task whose scan is incomplete. On a slow SMB share the walk
can take longer than the copy, so it must be visible and cancelable.

Per file: check policy → write to `<name>.omnicopy.part` in the target
directory while hashing the source → fsync → rename into place (re-checking the
collision) → optionally read back and hash the target → mark verified. On
cancel or error, delete the part; the entry keeps its error and can be retried.

Each selected root is appended to the target by basename (`T/F/...`); an
`append_source_path` option mirrors the parent chain. Two different sources can
map to the same destination path: that is an incoming-vs-incoming conflict,
resolved by the same policy engine (default ask; Keep both renames), never a
silent overwrite. An entry is keyed by `(task_id, source_root, relative_path)`;
its per-destination status, hash and error live in `file_target_states`, so a
multi-target copy can have one target verified and another failed. That file is
`partial`; the task finishes `done` with counters, and the CLI exits 2.

States are explicit: `pending → reading → writing → copied → verified`, plus
`skipped`, `error`, `scan_error`, `moved`, `deleted`, `mismatch`, `partial`. A
hash mismatch is a persisted state, not a generic error. Pause parks workers on
a condvar between chunks; stop flags the task and lets the active chunk finish
so no torn file survives.

One engine per session, enforced by a lock file. A second GUI launch focuses the
existing window. The CLI runs headless when the lock is free; if the GUI holds
it, the CLI exits 4 with a clear message (`--wait` polls) instead of starting a
second scheduler against the same queue. Local IPC handoff is an M6 improvement.

### Persistence

SQLite in WAL mode, one writer on the engine thread, batched entry updates
(about every 250 ms). `tasks`, `task_targets`, `file_entries`,
`file_target_states`, history, runs, speed samples, ignore lists, preferences,
checksum files. Full schema and engine command/event contract:
`replica/architecture.md` and `replica/schema.sql`.

### GUI

iced's Elm model: one `App` state, a `Message` enum, `update` returns commands,
engine events arrive through a subscription channel and are coalesced to 10 Hz.
The file table is virtualized (only the visible window is built). A
`theme` module defines tokens; icons are original SVGs. No blocking work on the
UI thread.

### CLI

`omnicopy copy|move|test|verify|addlist` with TeraCopy-compatible switches,
`--json` for automation, and exit codes: 0 ok, 2 partial, 1 fatal, 3 cancelled,
4 engine busy. Headless runs emit no UI.

### Testing

- Unit: policy table, path mapping, ignore rules, rename generation, hash
  formatting.
- Integration (temp dirs): copy tree, move across "volumes" (two temp roots
  where the platform allows it; volume identity faked through `PlatformOps`
  elsewhere), conflicts, incoming-vs-incoming collisions, cancel mid-file,
  resume after simulated restart, corrupt target to force a mismatch, symlink
  loops, long paths, unicode names.
- Windows CI specifics: cross-volume move and symlink creation run behind an
  env-provided second root or as a manual checklist when the runner lacks the
  privilege; symlink tests skip cleanly on `ERROR_PRIVILEGE_NOT_HELD`;
  disk-full is a Linux tmpfs test, with a small VHD for the optional nightly
  job.
- Property tests: every relative path stays inside the target; conflict policy
  is deterministic for the same inputs.
- CI: Linux + Windows, `cargo test --workspace`, clippy `-D warnings`, fmt.
- Manual: a checklist per milestone on both OSes; compact mode and dialogs are
  screenshot-tested by hand until iced has a stable harness.

## Roadmap

| Milestone | Scope | Screens | Done when |
| --- | --- | --- | --- |
| M0 | workspace, CI, error taxonomy, `PlatformOps` trait, schema | — | CI green on both OSes |
| M1 vertical slice | copy one folder → one target, progress, file list, verify-after-copy, part+rename | S01, S04, S05 | 10 GB copy verified; kill -9 leaves no false success; 100k-row list prototype scrolls |
| M2 queue + history | sequential queue, persistence, pause/stop/restart resume, sidebar, preferences basics | S02, S07 | 3 queued tasks survive restart and finish in order |
| M3 conflicts + errors | replace dialog, all policies, unattended, skip/retry, device-loss pause, reports | S10, S05 | every policy has a test; unplugged USB pauses and resumes |
| M4 verification | 5 algorithms, test mode, checksum files, verify later, CLI | S14 | checksum file round-trip; CLI exit codes tested |
| M5 full UI | target/status/log tabs, compact mode, themes, favorites, on-finish | S03, S06, S08, S09, S12 | feature matrix must-haves all `yes` |
| M6 polish + ship | packaging, README, demo, roadmap, first release | S13 | v0.1 on GitHub with Linux + Windows artifacts |
| M7 phase 3 | Explorer shell, VSS/ADS/ACL, tray, localization | — | behind Windows-only crate; opt-in |

## Risks

- **Table performance in iced:** mitigated by the M1 100k-row prototype; fall
  back to a custom canvas table if needed.
- **Pause/cancel correctness:** the most likely source of data bugs; every
  milestone keeps the kill -9 test.
- **Cross-platform semantics:** permissions, long paths, case sensitivity,
  symlinks. `PlatformOps` isolates them and CI covers both.
- **Scope:** 116 features is a quarter, not a weekend. Phases and the feature
  matrix are the contract; "everything" means "on the roadmap", not "in v0.1".
- **Brand:** publishing under a name too close to TeraCopy is a legal and
  reputational risk; `replica-brand` runs before launch.

## Calls made during the builder check

A fresh reviewer read the design and found nine gaps. All were design decisions,
not user decisions; these are the calls, recorded so they can be challenged:

1. **Process model:** one engine per session, exclusive lock file. Second GUI
   focuses the first; CLI runs headless when the lock is free, otherwise exits 4
   (`--wait` polls). IPC handoff is an M6 improvement.
2. **Path mapping:** each root is appended by basename (`T/F/...`);
   `append_source_path` mirrors the parent chain. Entries are keyed by
   `(task_id, source_root, relative_path)`, so two sources may legally map to
   the same destination; that is an incoming conflict resolved by the policy
   engine.
3. **Multi-target:** per-destination state in `file_target_states`; a file with
   one good and one failed target is `partial`; move to multiple targets copies
   and verifies all, then deletes the source.
4. **Hash mismatch:** persisted `mismatch` state, not `error` +
   `error_kind`. Easier filters, reports and retry logic.
5. **Scanning:** cancellable `scanning` phase with `ScanProgress`;
   `create_task` returns immediately and the queue waits for the scan.
6. **Drag & drop handler dialog:** out of v1; drops land on the window. Shell
   registration is phase 3.
7. **Conflict preview:** file-type icon, size, dates and path in v1; real image
   thumbnails are a phase-2 could-have.
8. **Buffers:** real settings wired to the engine (chunk size, buffers per
   worker, threads), not cosmetic controls.
9. **Windows CI:** volume identity faked through `PlatformOps`; cross-volume
   move, symlink creation and disk-full are gated tests or manual checklist
   items, so "same suite on both OSes" stays honest.

## What is left to the builder

- Visual identity, logo, palette and icon set (`replica-brand`).
- Exact table virtualization strategy inside iced.
- Packaging format choices (AppImage/deb, MSI/portable zip) and signing.
