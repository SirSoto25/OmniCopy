-- OmniCopy first migration. See replica/architecture.md for the rationale.
-- Decisions settled in the 2026-12-10 builder check:
--   * task state includes 'scanning'
--   * entries are keyed by (task_id, source_root, relative_path)
--   * per-target state lives in file_target_states (multi-target, M5)
--   * 'mismatch' and 'partial' are persisted file states
pragma journal_mode = wal;
pragma foreign_keys = on;

create table tasks (
  id integer primary key,
  kind text not null check (kind in ('copy','move','test','verify','delete')),
  state text not null check (state in
    ('queued','scanning','running','paused','stopping','verifying',
     'done','failed','cancelled')),
  source_paths text not null,
  options text not null default '{}',
  path_mode text not null default 'append_name'
    check (path_mode in ('append_name','append_source_path')),
  totals_files integer not null default 0,
  totals_folders integer not null default 0,
  totals_bytes integer not null default 0,
  error text,
  parent_task_id integer references tasks(id) on delete set null,
  created_at integer not null,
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
  patterns text not null default '[]'
);

create table preferences (
  key text primary key,
  value text not null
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
