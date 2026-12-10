# Architecture: OmniCopy (a rebuild of TeraCopy's core features)

Desktop file-copy utility. Rust workspace, local-only, no server, no accounts.
Reads `replica/recon.md` and `replica/features.csv`.

## Stack

| layer | choice | why |
| --- | --- | --- |
| language | Rust 2024, stable 1.99+ | one binary per platform, no runtime, the user asked for Rust |
| GUI | iced 0.14 (MIT) | pure Rust, Elm-style state, cross-platform, good fit for a queue + live progress |
| copy engine | custom, `std::thread` + `crossbeam-channel` | file I/O is blocking; threads give pause/cancel control and per-chunk progress without an async runtime |
| hashing | `crc32fast`, `md-5`, `sha1`, `sha2`, `blake3`, `xxhash-rust` behind one trait | on-the-fly hashing with a small, auditable dependency set |
| database | SQLite via `rusqlite` (bundled) | zero-install local persistence for queue, history and file lists |
| dialogs | `rfd` (native file/folder pickers) | native on Linux (GTK/XDG portal) and Windows |
| config | TOML via `serde` + `toml` | human-editable, portable-mode friendly |
| CLI | `clap` 4 | same core, automatable, testable |
| logging | `tracing` + `tracing-subscriber` | structured logs, file + stderr |
| errors | `thiserror` in core, `anyhow` at the edges | typed error taxonomy for per-file status |
| tests | `cargo test`, `tempfile`, `assert_fs`, `proptest` | real temp files, property tests for path mapping/policies |
| CI | GitHub Actions, Linux + Windows | cross-platform from day one |
| packaging | `cargo-dist` (archives) then AppImage/deb + MSI | public releases on GitHub |

No async runtime in v1. Future network features can use `tokio` in their own
crate without touching the engine.

### Workspace layout

```
omnicopy/
  crates/
    omnicopy-core/     model, engine, hashing, conflict policies, SQLite, reports
    omnicopy-gui/      iced app, screens, theme, icons (original assets)
    omnicopy-cli/      clap front-end over core
    omnicopy-platform/ OS-specific: attributes, volumes, long paths, later shell/VSS
  replica/             recon + architecture (reference only, never shipped)
  docs/                design, roadmap, ADRs
```

Dependency direction: `gui` and `cli` depend on `core`; `core` depends on
`platform` only through a trait (`PlatformOps`) so tests can fake it.

### Process model

One engine per user session. The process that owns the engine holds an
exclusive lock file (`$XDG_RUNTIME_DIR/omnicopy.lock` on Linux,
`%LOCALAPPDATA%\OmniCopy\omnicopy.lock` on Windows) and is the only SQLite
writer. A second GUI launch focuses the existing window. The CLI: if the lock
is free it runs headless; if the GUI holds it, it exits with code 4 and a clear
message (`--wait` / `--timeout` polls), because two schedulers rebuilding the
same queue is how files get copied twice. Local IPC handoff is a should-have
for M6, not v0.1.

## Schema

Tables: 9. Access rules: single-user local app, no auth. The SQLite file lives
in the OS config dir (or next to the binary in portable mode) with `0600`
permissions; no network surface. Every write goes through the core data layer,
never from the UI.

```sql
-- replica/schema.sql (first migration)
pragma journal_mode = wal;
pragma foreign_keys = on;

create table tasks (
  id integer primary key,
  kind text not null check (kind in ('copy','move','test','verify','delete')),
  state text not null check (state in
    ('queued','scanning','running','paused','stopping','verifying',
     'done','failed','cancelled')),
  source_paths text not null,          -- json array, ordered
  options text not null default '{}',  -- json: policy, hash, metadata, verify
  path_mode text not null default 'append_name'
    check (path_mode in ('append_name','append_source_path')),
  totals_files integer not null default 0,
  totals_folders integer not null default 0,
  totals_bytes integer not null default 0,
  error text,
  parent_task_id integer references tasks(id) on delete set null,
  created_at integer not null,          -- unix ms, UTC
  started_at integer,
  finished_at integer,
  history_expires_at integer
);
create index tasks_state_created on tasks (state, created_at desc);
create index tasks_history on tasks (history_expires_at);

create table task_targets (
  id integer primary key,
  task_id integer not null references tasks(id) on delete cascade,
  path text not null,
  volume_id text,
  fs_type text,
  free_bytes integer,
  position integer not null default 0
);
create index task_targets_task on task_targets (task_id);

create table file_entries (
  id integer primary key,
  task_id integer not null references tasks(id) on delete cascade,
  source_root text not null,
  source_path text not null,
  relative_path text not null,
  kind text not null default 'file' check (kind in ('file','dir','symlink')),
  size integer not null default 0,
  mtime_ms integer,
  attributes text,
  status text not null default 'pending' check (status in
    ('pending','reading','writing','copied','tested','verified','moved',
     'skipped','error','scan_error','deleted','mismatch','partial')),
  source_hash text,
  error_kind text,
  error_message text,
  attempts integer not null default 0,
  ignored integer not null default 0,
  selected integer not null default 1,
  sort_index integer not null default 0
);
create index file_entries_task_status on file_entries (task_id, status);
create index file_entries_task_sort on file_entries (task_id, sort_index);
create unique index file_entries_task_source on file_entries (task_id, source_root, relative_path);

create table file_target_states (
  id integer primary key,
  entry_id integer not null references file_entries(id) on delete cascade,
  target_id integer not null references task_targets(id) on delete cascade,
  dest_path text not null,
  status text not null default 'pending' check (status in
    ('pending','writing','copied','verified','skipped','error','mismatch','deleted')),
  target_hash text,
  error_kind text,
  error_message text,
  bytes_done integer not null default 0
);
create unique index file_target_states_pair on file_target_states (entry_id, target_id);
create index file_target_states_target_status on file_target_states (target_id, status);

create table favorite_targets (
  path text primary key,
  added_at integer not null
);

create table recent_targets (
  path text primary key,
  last_used_at integer not null
);

create table ignore_lists (
  id integer primary key,
  name text not null unique,
  built_in integer not null default 0,
  auto_apply integer not null default 0,
  patterns text not null default '[]'   -- json array of name/extension/folder rules
);

create table preferences (
  key text primary key,
  value text not null                    -- json scalar
);

create table runs (
  id integer primary key,
  task_id integer not null references tasks(id) on delete cascade,
  run_index integer not null,
  started_at integer not null,
  ended_at integer,
  log text not null default ''
);
create index runs_task on runs (task_id, run_index);

create table speed_samples (
  run_id integer not null references runs(id) on delete cascade,
  t_ms integer not null,
  bytes_per_sec integer not null,
  primary key (run_id, t_ms)
);

create table checksum_files (
  id integer primary key,
  task_id integer not null references tasks(id) on delete cascade,
  algorithm text not null,
  path text not null,
  created_at integer not null
);
```

Rules: timestamps are unix milliseconds in UTC; statuses are CHECK-constrained;
every task-owned row cascades. A file entry is identified by
`(task_id, source_root, relative_path)`; its per-destination path, status and
hash live in `file_target_states`, one row per target. The queue is rebuilt from
`tasks` where `state in ('queued','scanning','running','paused','stopping')` on
startup. A task that finishes with failed entries stays `done` and carries the
counters; the CLI reports exit code 2.

## API (engine boundary, not HTTP)

The GUI never touches the filesystem. It sends commands to an engine thread and
renders events. Same contract for the CLI, which can run headless.

| command | does | who | input | output | flow |
| --- | --- | --- | --- | --- | --- |
| `create_task` | persist a queued task and start scanning on a worker | GUI/CLI | kind, sources, targets, options | task_id (state `scanning`) | F01, F02 |
| `cancel_scan` | stop enumeration, keep what was found so far | GUI/CLI | task_id | state events | F01 |
| `start` | run the next fully scanned task | GUI/CLI | task_id | state events | F01 |
| `pause` / `resume` | cooperative pause of the active task | GUI | task_id | state events | F07 |
| `stop` | cancel, keep the list resumable | GUI | task_id | state events | F07 |
| `skip_file` | skip the file currently being processed | GUI | task_id | entry event | F04 |
| `retry_failed` | re-queue failed/skipped entries | GUI/CLI | task_id | state events | F04 |
| `resolve_conflict` | apply a decision and optional "for all" | GUI | conflict_id, decision | entry events | F01, F02, F10 |
| `set_options` | change policy/hash/metadata before start | GUI/CLI | task_id, patch | task update | F01 |
| `remove_entries` | drop selected rows before start | GUI | task_id, entry_ids | task update | F11 |
| `apply_ignore_list` | mark matching entries ignored | GUI | task_id, list_id | entries update | F11 |
| `clone_rescan` | duplicate task, re-enumerate sources | GUI | task_id | new task | F13 |
| `delete_task` / `clear_history` | remove history rows | GUI | task_id / none | list update | F14 |
| `test` | read-only hash pass over sources | GUI/CLI | task_id | progress + hashes | F05 |
| `verify` | re-read targets and compare stored hashes | GUI/CLI | task_id | progress + result | F06 |
| `save_checksums` | write .md5/.sha256/.blake3 file | GUI/CLI | task_id, algorithm, where | file path | F08 |
| `export_report` | write HTML/CSV/TXT | GUI/CLI | task_id, scope, format, where | file path | F09 |

Events (engine → UI, ordered per task): `TaskCreated`, `TaskStateChanged`,
`EntryStateChanged`, `ScanProgress { files, bytes }`, `Progress { bytes_done,
bytes_total, files_done, files_skipped, files_failed, speed_bps, eta_s }`,
`SpeedSample`, `ConflictRequested { conflict_id, incoming, existing }`,
`LogLine`, `TaskFinished { outcome }`. Progress is coalesced to 10 Hz so a
100k-file list cannot flood the UI.

CLI: `omnicopy copy|move|test|verify|addlist SRC [DST] [--skip-all]
[--overwrite-all] [--overwrite-older] [--overwrite-diff-size] [--rename-copied]
[--rename-destination] [--no-close|--close] [--json]`, exit code 0 success,
2 partial (failed entries), 1 fatal, 3 cancelled, 4 engine busy (GUI running).
`addlist` reads one absolute path per line.

"Webhooks in/out": none. "Jobs": the queue scheduler (one active task) and the
history retention purge (daily, on startup).

## The parts that bite

- **Pause/cancel semantics:** cooperative flags checked every 1 MiB chunk;
  workers park on a condvar when paused; `stop` must not leave a half-written
  file claiming success. Write to `<name>.omnicopy.part` and rename into place,
  or delete the part on cancel. Decide once and test it on every platform.
- **Verification pipeline:** hash while reading (source) and re-read the target
  after rename; never hash the same bytes twice in the same pass. A mismatch is
  a first-class state, not a generic error.
- **Conflict races:** between "check target exists" and "rename part into
  place" another process can create the file. Re-check at rename time and fall
  back to the selected policy; keep the "apply to all" decision per task.
- **Path mapping and incoming collisions:** each selected root is appended by
  basename by default (`T/F/...`); `append_source_path` mirrors the parent
  chain. Two different sources can map to the same `dest_path` for a target;
  that is an incoming-vs-incoming conflict, resolved by the same policy engine
  (default ask, Keep both renames), never a silent overwrite. The DB unique key
  is the source identity, not the destination path.
- **Scanning:** enumeration is its own cancellable phase (`scanning`,
  `ScanProgress`); `create_task` returns before the walk ends, and the queue
  never starts a task whose scan is incomplete. 100k files on SMB can take
  longer than the copy.
- **Multi-target:** fan-out is a second dimension; each target has its own
  state, hash and error, and a file with one verified and one failed target is
  `partial`. Move with multiple targets copies to all, verifies all, then
  deletes the source.
- **Path safety:** `relative_path` comes from a scan; join it and reject `..`,
  absolute components and symlink escapes before writing. Windows long paths
  need the `\\?\` prefix, UNC paths need their own handling.
- **Symlinks and junctions:** match TeraCopy's documented policy (copy file
  symlink content, skip directory symlinks/junctions with a visible error);
  prevent loops during enumeration with a visited set.
- **Free space:** check before writing but treat it as advisory; the disk can
  fill mid-task. Handle `ENOSPC` per file and keep going.
- **Same-volume move:** `rename` only when source and target resolve to the same
  device; otherwise copy+verify+delete, and never report success before the
  delete.
- **Case-insensitive targets:** Windows and some Linux mounts treat `A.txt` and
  `a.txt` as the same. Detect collisions case-insensitively on those volumes.
- **SQLite crash safety:** WAL, one writer connection on the engine thread;
  batch entry updates in transactions (e.g. every 250 ms) so a kill -9 loses at
  most a fraction of a second, not the task.
- **UI backpressure:** virtualize the file table; the UI holds only the visible
  window plus aggregate counters, never 100k widgets.
- **Metadata:** timestamps via `filetime`; attributes/permissions through
  `PlatformOps`; ACL/ADS/VSS are phase 3 and must fail closed, not silently.
- **Device loss:** unplugged USB/SMB drop yields `DeviceLost`; wait with
  backoff up to the retry limit, then mark the task paused (not failed) so the
  user can reconnect and resume.

## Build order

1. **Vertical slice (M1):** copy one folder to one target, with live progress,
   per-file list, and post-copy hash verification. Screens S01, S04, S05;
   tables `tasks`, `task_targets`, `file_entries`, `file_target_states`;
   commands `create_task`, `cancel_scan`, `start`; scanning visible; no queue,
   no conflicts UI (default overwrite), no history.
2. **Must-haves (M2–M4):** queue + history + restart resume + single-instance
   lock (S02, S07); conflict dialog + error recovery (S10, F04); move +
   same-volume rename; retries; checksum algorithms + test/verify (S14); CLI.
3. **Should-haves (M5–M6):** target tab, status/log tabs, compact mode,
   preferences, reports, ignore lists, multi-target, Linux/Windows metadata,
   packaging.
4. **Could/phase 3 (M7+):** Explorer shell extension, VSS/ADS/ACL, tray,
   themes polish, localization. Fixes from `replica-entrepreneur`.

Each milestone is shippable and tagged; `features.csv` `clone` flips to `yes`
only when its acceptance test passes on Linux and Windows CI.
