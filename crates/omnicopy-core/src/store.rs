use crate::model::*;
use fs2::FileExt;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("task {0} not found")]
    NotFound(TaskId),
    #[error("database is locked by another OmniCopy process")]
    Locked,
}

pub struct Store {
    conn: Connection,
    _lock: Option<File>,
    _key: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreatedTask {
    pub id: TaskId,
    pub targets: Vec<TargetRecord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetRecord {
    pub id: TargetId,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskRecord {
    pub id: TaskId,
    pub kind: TaskKind,
    pub state: TaskState,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub options: CopyOptions,
    pub path_mode: PathMode,
    pub totals: Totals,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredEntry {
    pub id: EntryId,
    pub task_id: TaskId,
    pub source_root: PathBuf,
    pub source_path: PathBuf,
    pub relative_path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub mtime_ms: Option<i64>,
    pub status: EntryStatus,
    pub source_hash: Option<String>,
    pub error_message: Option<String>,
    pub targets: Vec<EntryTargetState>,
    /// Destination root per target, in the same order as `targets`.
    pub target_roots: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntryTargetState {
    pub target_id: TargetId,
    pub dest_path: PathBuf,
    pub status: EntryStatus,
    pub target_hash: Option<String>,
    pub error_message: Option<String>,
}

struct TaskRow {
    id: TaskId,
    kind: String,
    state: String,
    sources: String,
    options: String,
    path_mode: String,
    totals_files: i64,
    totals_folders: i64,
    totals_bytes: i64,
    error: Option<String>,
    created_at: i64,
}

struct JoinedEntry {
    entry_id: EntryId,
    task_id: TaskId,
    source_root: String,
    source_path: String,
    relative_path: String,
    kind: String,
    size: i64,
    mtime_ms: Option<i64>,
    status: String,
    source_hash: Option<String>,
    error_message: Option<String>,
    target_id: Option<TargetId>,
    dest_path: Option<String>,
    target_status: Option<String>,
    target_hash: Option<String>,
    target_error: Option<String>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let _file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(path)?;
        }
        let lock_path = path.with_file_name(format!(
            "{}.lock",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "omnicopy.db".to_string())
        ));
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|error| {
                if is_lock_contention(&error) {
                    StoreError::Locked
                } else {
                    StoreError::Io(error)
                }
            })?;
        match lock.try_lock_exclusive() {
            Ok(()) => {}
            Err(error) if is_lock_contention(&error) => return Err(StoreError::Locked),
            Err(error) => return Err(StoreError::Io(error)),
        }
        let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let key = if cfg!(windows) {
            PathBuf::from(key.to_string_lossy().to_lowercase())
        } else {
            key
        };
        {
            let mut locked = locked_paths().lock().unwrap();
            if !locked.insert(key.clone()) {
                return Err(StoreError::Locked);
            }
        }
        let conn = Connection::open(path)?;
        let store = Self {
            conn,
            _lock: Some(lock),
            _key: Some(key),
        };
        store.configure()?;
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn,
            _lock: None,
            _key: None,
        };
        store.configure()?;
        store.migrate()?;
        Ok(store)
    }

    fn configure(&self) -> Result<(), StoreError> {
        self.conn
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        Ok(())
    }

    fn migrate(&self) -> Result<(), StoreError> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            self.conn
                .execute_batch(include_str!("../migrations/001_init.sql"))?;
            self.conn.execute_batch("PRAGMA user_version = 1;")?;
        }
        Ok(())
    }

    pub fn create_task(&mut self, new: &NewTask) -> Result<CreatedTask, StoreError> {
        let sources = serde_json::to_string(&new.sources)?;
        let options = serde_json::to_string(&new.options)?;
        let now = now_ms();
        let tx = self.conn.transaction()?;
        tx.execute(
            "insert into tasks (kind, state, source_paths, options, path_mode, created_at)
             values (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                new.kind.as_str(),
                TaskState::Queued.as_str(),
                sources,
                options,
                new.path_mode.as_str(),
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let mut targets = Vec::with_capacity(new.targets.len());
        for (position, path) in new.targets.iter().enumerate() {
            tx.execute(
                "insert into task_targets (task_id, path, position) values (?1, ?2, ?3)",
                params![id, path_to_string(path), position as i64],
            )?;
            targets.push(TargetRecord {
                id: tx.last_insert_rowid(),
                path: path.clone(),
            });
        }
        tx.commit()?;
        Ok(CreatedTask { id, targets })
    }

    pub fn insert_entries(
        &mut self,
        task_id: TaskId,
        targets: &[TargetRecord],
        entries: &[EntryDraft],
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for (sort_index, entry) in entries.iter().enumerate() {
            let status = if entry.error.is_some() {
                EntryStatus::ScanError
            } else {
                EntryStatus::Pending
            };
            tx.execute(
                "insert into file_entries
                 (task_id, source_root, source_path, relative_path, kind, size, mtime_ms,
                  attributes, status, error_message, attempts, ignored, selected, sort_index)
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 0, 1, ?11)",
                params![
                    task_id,
                    path_to_string(&entry.source_root),
                    path_to_string(&entry.source_path),
                    path_to_string(&entry.relative_path),
                    entry.kind.as_str(),
                    entry.size as i64,
                    entry.mtime_ms,
                    entry.attributes,
                    status.as_str(),
                    entry.error,
                    sort_index as i64
                ],
            )?;
            let entry_id = tx.last_insert_rowid();
            for target in targets {
                let dest = target.path.join(&entry.relative_path);
                tx.execute(
                    "insert into file_target_states
                     (entry_id, target_id, dest_path, status, bytes_done)
                     values (?1, ?2, ?3, ?4, 0)",
                    params![
                        entry_id,
                        target.id,
                        path_to_string(&dest),
                        EntryStatus::Pending.as_str()
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn task(&self, id: TaskId) -> Result<TaskRecord, StoreError> {
        let row = self
            .conn
            .query_row(
                "select id, kind, state, source_paths, options, path_mode,
                        totals_files, totals_folders, totals_bytes, error, created_at
                 from tasks where id = ?1",
                [id],
                |row| {
                    Ok(TaskRow {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        state: row.get(2)?,
                        sources: row.get(3)?,
                        options: row.get(4)?,
                        path_mode: row.get(5)?,
                        totals_files: row.get(6)?,
                        totals_folders: row.get(7)?,
                        totals_bytes: row.get(8)?,
                        error: row.get(9)?,
                        created_at: row.get(10)?,
                    })
                },
            )
            .optional()?
            .ok_or(StoreError::NotFound(id))?;

        let sources: Vec<PathBuf> = serde_json::from_str(&row.sources)?;
        let options: CopyOptions = serde_json::from_str(&row.options)?;
        let mut target_stmt = self
            .conn
            .prepare("select path from task_targets where task_id = ?1 order by position, id")?;
        let targets = target_stmt
            .query_map([id], |row| row.get::<_, String>(0))?
            .map(|path| path.map(PathBuf::from))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(TaskRecord {
            id: row.id,
            kind: TaskKind::from_db(&row.kind),
            state: TaskState::from_db(&row.state),
            sources,
            targets,
            options,
            path_mode: PathMode::from_db(&row.path_mode),
            totals: Totals {
                files: row.totals_files.max(0) as u64,
                folders: row.totals_folders.max(0) as u64,
                bytes: row.totals_bytes.max(0) as u64,
            },
            error: row.error,
            created_at: row.created_at,
        })
    }

    pub fn entries(&self, task_id: TaskId) -> Result<Vec<StoredEntry>, StoreError> {
        let target_roots: Vec<(TargetId, PathBuf)> = self
            .targets(task_id)?
            .into_iter()
            .map(|target| (target.id, target.path))
            .collect();
        let mut stmt = self.conn.prepare(
            "select e.id, e.task_id, e.source_root, e.source_path, e.relative_path,
                    e.kind, e.size, e.mtime_ms, e.status, e.source_hash, e.error_message,
                    t.target_id, t.dest_path, t.status, t.target_hash, t.error_message
             from file_entries e
             left join file_target_states t on t.entry_id = e.id
             where e.task_id = ?1
             order by e.sort_index, e.id, t.target_id",
        )?;
        let rows = stmt.query_map([task_id], |row| {
            Ok(JoinedEntry {
                entry_id: row.get(0)?,
                task_id: row.get(1)?,
                source_root: row.get(2)?,
                source_path: row.get(3)?,
                relative_path: row.get(4)?,
                kind: row.get(5)?,
                size: row.get(6)?,
                mtime_ms: row.get(7)?,
                status: row.get(8)?,
                source_hash: row.get(9)?,
                error_message: row.get(10)?,
                target_id: row.get(11)?,
                dest_path: row.get(12)?,
                target_status: row.get(13)?,
                target_hash: row.get(14)?,
                target_error: row.get(15)?,
            })
        })?;

        let mut entries: Vec<StoredEntry> = Vec::new();
        let mut current: Option<StoredEntry> = None;
        for row in rows {
            let row = row?;
            let is_new = current
                .as_ref()
                .map(|entry| entry.id != row.entry_id)
                .unwrap_or(true);
            if is_new {
                if let Some(entry) = current.take() {
                    entries.push(entry);
                }
                current = Some(StoredEntry {
                    id: row.entry_id,
                    task_id: row.task_id,
                    source_root: PathBuf::from(row.source_root),
                    source_path: PathBuf::from(row.source_path),
                    relative_path: PathBuf::from(row.relative_path),
                    kind: EntryKind::from_db(&row.kind),
                    size: row.size.max(0) as u64,
                    mtime_ms: row.mtime_ms,
                    status: EntryStatus::from_db(&row.status),
                    source_hash: row.source_hash,
                    error_message: row.error_message,
                    targets: Vec::new(),
                    target_roots: Vec::new(),
                });
            }
            if let (Some(target_id), Some(dest_path)) = (row.target_id, row.dest_path)
                && let Some(entry) = current.as_mut()
            {
                entry.targets.push(EntryTargetState {
                    target_id,
                    dest_path: PathBuf::from(dest_path),
                    status: EntryStatus::from_db(row.target_status.as_deref().unwrap_or("")),
                    target_hash: row.target_hash,
                    error_message: row.target_error,
                });
            }
        }
        if let Some(entry) = current {
            entries.push(entry);
        }
        for entry in &mut entries {
            entry.target_roots = entry
                .targets
                .iter()
                .map(|target| {
                    target_roots
                        .iter()
                        .find(|(id, _)| *id == target.target_id)
                        .map(|(_, path)| path.clone())
                        .unwrap_or_default()
                })
                .collect();
        }
        Ok(entries)
    }

    pub fn set_task_state(&mut self, id: TaskId, state: TaskState) -> Result<(), StoreError> {
        let changed = self.conn.execute(
            "update tasks set
                state = ?1,
                started_at = case when ?1 = 'running' and started_at is null then ?2 else started_at end,
                finished_at = case when ?1 in ('done','failed','cancelled') then ?2 else finished_at end
             where id = ?3",
            params![state.as_str(), now_ms(), id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    pub fn set_checksum_file(
        &mut self,
        task_id: TaskId,
        algorithm: HashAlgorithm,
        path: &Path,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "insert into checksum_files (task_id, algorithm, path, created_at) values (?1, ?2, ?3, ?4)",
            params![
                task_id,
                algorithm.as_str(),
                path_to_string(path),
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn set_task_kind(&mut self, id: TaskId, kind: TaskKind) -> Result<(), StoreError> {
        self.conn.execute(
            "update tasks set kind = ?1 where id = ?2",
            params![kind.as_str(), id],
        )?;
        Ok(())
    }

    pub fn set_task_error(&mut self, id: TaskId, error: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute(
            "update tasks set error = ?1 where id = ?2",
            params![error, id],
        )?;
        Ok(())
    }

    pub fn set_task_totals(&mut self, id: TaskId, totals: Totals) -> Result<(), StoreError> {
        let changed = self.conn.execute(
            "update tasks set totals_files = ?1, totals_folders = ?2, totals_bytes = ?3 where id = ?4",
            params![
                totals.files as i64,
                totals.folders as i64,
                totals.bytes as i64,
                id
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(id));
        }
        Ok(())
    }

    pub fn set_entry_status(
        &mut self,
        id: EntryId,
        status: EntryStatus,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_entries set status = ?1, error_message = ?2 where id = ?3",
            params![status.as_str(), error, id],
        )?;
        Ok(())
    }

    pub fn set_entry_hash(&mut self, id: EntryId, hash: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_entries set source_hash = ?1 where id = ?2",
            params![hash, id],
        )?;
        Ok(())
    }

    pub fn set_target_dest_path(
        &mut self,
        entry_id: EntryId,
        target_id: TargetId,
        path: &Path,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_target_states set dest_path = ?1 where entry_id = ?2 and target_id = ?3",
            params![path_to_string(path), entry_id, target_id],
        )?;
        Ok(())
    }

    pub fn set_target_state(
        &mut self,
        entry_id: EntryId,
        target_id: TargetId,
        status: EntryStatus,
        hash: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_target_states
             set status = ?1, target_hash = ?2, error_message = ?3
             where entry_id = ?4 and target_id = ?5",
            params![status.as_str(), hash, error, entry_id, target_id],
        )?;
        Ok(())
    }

    pub fn delete_task(&mut self, id: TaskId) -> Result<(), StoreError> {
        self.conn.execute(
            "delete from tasks where id = ?1 and state in ('done','failed','cancelled')",
            [id],
        )?;
        Ok(())
    }

    pub fn reset_verify_entries(&mut self, task_id: TaskId) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_entries set status = 'pending'
             where task_id = ?1 and kind = 'file'",
            [task_id],
        )?;
        Ok(())
    }

    pub fn reset_writing(&mut self, task_id: TaskId) -> Result<(), StoreError> {
        self.conn.execute(
            "update file_target_states set status = 'pending'
             where status = 'writing'
               and entry_id in (select id from file_entries where task_id = ?1)",
            [task_id],
        )?;
        self.conn.execute(
            "update file_entries set status = 'pending'
             where task_id = ?1 and status = 'writing'",
            [task_id],
        )?;
        Ok(())
    }

    pub fn recoverable_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "select id from tasks
             where state in ('queued','scanning','running','paused','stopping')
             order by created_at, id",
        )?;
        let ids = stmt
            .query_map([], |row| row.get::<_, TaskId>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.task(id)).collect()
    }

    pub fn preferences(&self) -> Result<Preferences, StoreError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "select value from preferences where key = 'preferences'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match value {
            Some(value) => Ok(serde_json::from_str(&value)?),
            None => Ok(Preferences::default()),
        }
    }

    pub fn set_preferences(&mut self, preferences: &Preferences) -> Result<(), StoreError> {
        let value = serde_json::to_string(preferences)?;
        self.conn.execute(
            "insert into preferences (key, value) values ('preferences', ?1)
             on conflict(key) do update set value = excluded.value",
            [value],
        )?;
        Ok(())
    }

    pub fn retry_failed(&mut self, task_id: TaskId) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "update file_entries set status = 'pending', error_message = null, attempts = 0
             where task_id = ?1 and status in ('error','mismatch','skipped')",
            [task_id],
        )?;
        tx.execute(
            "update file_target_states set status = 'pending', target_hash = null, error_message = null
             where status in ('error','mismatch','skipped')
               and entry_id in (select id from file_entries where task_id = ?1)",
            [task_id],
        )?;
        tx.commit()?;
        Ok(changed)
    }

    pub fn set_task_options(
        &mut self,
        id: TaskId,
        options: &CopyOptions,
    ) -> Result<(), StoreError> {
        let value = serde_json::to_string(options)?;
        self.conn.execute(
            "update tasks set options = ?1 where id = ?2",
            params![value, id],
        )?;
        Ok(())
    }

    pub fn set_history_expiry(
        &mut self,
        id: TaskId,
        expires_at: Option<i64>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "update tasks set history_expires_at = ?1 where id = ?2",
            params![expires_at, id],
        )?;
        Ok(())
    }

    pub fn purge_history(&mut self, now_ms: i64) -> Result<usize, StoreError> {
        let removed = self.conn.execute(
            "delete from tasks
             where history_expires_at is not null
               and history_expires_at <= ?1
               and state in ('done','failed','cancelled')",
            [now_ms],
        )?;
        Ok(removed)
    }

    pub fn clear_history(&mut self) -> Result<usize, StoreError> {
        let removed = self.conn.execute(
            "delete from tasks where state in ('done','failed','cancelled')",
            [],
        )?;
        Ok(removed)
    }

    pub fn all_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("select id from tasks order by created_at desc, id desc")?;
        let ids = stmt
            .query_map([], |row| row.get::<_, TaskId>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.task(id)).collect()
    }

    pub fn queued_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "select id from tasks where state = 'queued' order by created_at asc, id asc",
        )?;
        let ids = stmt
            .query_map([], |row| row.get::<_, TaskId>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.task(id)).collect()
    }

    pub fn add_favorite(&mut self, path: &Path, now_ms: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "insert into favorite_targets (path, added_at) values (?1, ?2)
             on conflict(path) do update set added_at = excluded.added_at",
            params![path_to_string(path), now_ms],
        )?;
        Ok(())
    }

    pub fn remove_favorite(&mut self, path: &Path) -> Result<usize, StoreError> {
        let removed = self.conn.execute(
            "delete from favorite_targets where path = ?1",
            params![path_to_string(path)],
        )?;
        Ok(removed)
    }

    pub fn favorites(&self) -> Result<Vec<PathBuf>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("select path from favorite_targets order by added_at desc, path")?;
        let favorites = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|path| path.map(PathBuf::from))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(favorites)
    }

    pub fn remember_recent(&mut self, path: PathBuf, now_ms: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "insert into recent_targets (path, last_used_at) values (?1, ?2)
             on conflict(path) do update set last_used_at = excluded.last_used_at",
            params![path_to_string(&path), now_ms],
        )?;
        self.conn.execute(
            "delete from recent_targets where path not in
             (select path from recent_targets order by last_used_at desc, path limit 20)",
            [],
        )?;
        Ok(())
    }

    pub fn recents(&self) -> Result<Vec<PathBuf>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("select path from recent_targets order by last_used_at desc, path limit 20")?;
        let recents = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|path| path.map(PathBuf::from))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(recents)
    }

    pub fn has_queued_tasks(&self) -> Result<bool, StoreError> {
        let count: i64 = self.conn.query_row(
            "select count(*) from tasks where state in ('queued','scanning','running','paused','stopping')",
            [],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn has_paused_tasks(&self) -> Result<bool, StoreError> {
        let count: i64 = self.conn.query_row(
            "select count(*) from tasks where state = 'paused'",
            [],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn targets(&self, task_id: TaskId) -> Result<Vec<TargetRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "select id, path from task_targets where task_id = ?1 order by position, id",
        )?;
        let targets = stmt
            .query_map([task_id], |row| {
                Ok(TargetRecord {
                    id: row.get(0)?,
                    path: PathBuf::from(row.get::<_, String>(1)?),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(targets)
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn locked_paths() -> &'static Mutex<HashSet<PathBuf>> {
    static LOCKED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    LOCKED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_lock_contention(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::WouldBlock {
        return true;
    }
    matches!(error.raw_os_error(), Some(32 | 33))
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(key) = &self._key
            && let Ok(mut locked) = locked_paths().lock()
        {
            locked.remove(key);
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
