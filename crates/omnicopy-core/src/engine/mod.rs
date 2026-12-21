use crate::checksum::{self, ChecksumVerdict};
use crate::conflict::{ConflictDecision, FileMeta, decide, free_name};
use crate::copy::{CopyControl, CopyError, DestinationMode, copy_file_with_mode};
use crate::hash::{hash_file, verify_file};
use crate::model::{
    ConflictPolicy, EntryId, EntryKind, EntryStatus, HashAlgorithm, NewTask, PathMode, Preferences,
    TargetId, TaskId, TaskKind, TaskState,
};
use crate::platform::PlatformOps;
use crate::report::{ReportFormat, write_report};
use crate::scan::{ScanError, Scanned, scan_task};
use crate::store::{Store, StoreError, StoredEntry, TargetRecord, TaskRecord};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, select, unbounded};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub mod event;

pub use event::{
    ConflictFile, EngineEvent, EntrySnapshot, TargetSnapshot, TaskOutcome, TaskSummary,
    WorkerProgress,
};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("engine stopped")]
    Stopped,
    #[error("engine timed out")]
    Timeout,
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("engine error: {0}")]
    Engine(String),
}

enum Command {
    CreateTask {
        task: NewTask,
        reply: Sender<Result<TaskId, String>>,
    },
    Start(TaskId),
    CancelScan(TaskId),
    CancelTask(TaskId),
    LoadTask(TaskId),
    DeleteTask(TaskId),
    ClearHistory,
    LoadPreferences,
    SetPreferences(Preferences),
    ResolveConflict {
        task_id: TaskId,
        entry_id: EntryId,
        policy: ConflictPolicy,
        apply_to_all: bool,
    },
    RetryFailed(TaskId),
    LoadTargets,
    AddFavorite(PathBuf),
    RemoveFavorite(PathBuf),
    ExportReport {
        task_id: TaskId,
        path: PathBuf,
        format: ReportFormat,
        only_failed: bool,
    },
    Test {
        sources: Vec<PathBuf>,
        reply: Sender<Result<TaskId, String>>,
    },
    Verify(TaskId),
    SaveChecksums {
        task_id: TaskId,
        path: PathBuf,
        algorithm: HashAlgorithm,
        from_source: bool,
    },
    VerifyChecksumFile {
        task_id: TaskId,
        path: PathBuf,
        algorithm: Option<HashAlgorithm>,
        root: Option<PathBuf>,
        reply: Sender<Result<ChecksumVerdict, String>>,
    },
    Pause(TaskId),
    Resume(TaskId),
    Stop(TaskId),
    SkipCurrent(TaskId),
    Recover,
    Shutdown,
}

enum Internal {
    ScanProgress {
        task_id: TaskId,
        files: u64,
        bytes: u64,
    },
    ScanDone {
        task_id: TaskId,
        result: Result<Scanned, ScanError>,
    },
    EntryUpdated {
        task_id: TaskId,
        entry: EntrySnapshot,
    },
    ConflictRequested {
        task_id: TaskId,
        entry_id: EntryId,
        incoming: ConflictFile,
        existing: ConflictFile,
        reply: Sender<ConflictPolicy>,
    },
    EntryDestRenamed {
        task_id: TaskId,
        entry_id: EntryId,
        target_id: TargetId,
        dest_path: PathBuf,
    },
    LogLine {
        task_id: TaskId,
        line: String,
    },
    Progress {
        task_id: TaskId,
        bytes_done: u64,
        bytes_total: u64,
        files_done: u32,
        files_skipped: u32,
        files_failed: u32,
        speed_bps: f64,
        eta_secs: Option<u64>,
        workers: Vec<WorkerProgress>,
    },
    Finished {
        task_id: TaskId,
        outcome: TaskOutcome,
        error: Option<String>,
    },
}

struct TargetResult {
    target_id: TargetId,
    dest_path: PathBuf,
    status: EntryStatus,
    hash: Option<String>,
    error: Option<String>,
}

struct WorkerSlot {
    entry: AtomicI64,
    bytes_done: AtomicU64,
    bytes_total: AtomicU64,
}

impl WorkerSlot {
    fn new() -> Self {
        Self {
            entry: AtomicI64::new(-1),
            bytes_done: AtomicU64::new(0),
            bytes_total: AtomicU64::new(0),
        }
    }

    fn reset(&self) {
        self.entry.store(-1, Ordering::Relaxed);
        self.bytes_done.store(0, Ordering::Relaxed);
        self.bytes_total.store(0, Ordering::Relaxed);
    }
}

struct TaskControl {
    control: CopyControl,
    targets: Vec<TargetRecord>,
    start_requested: bool,
    skip_target: Arc<AtomicI64>,
    current_entry: Arc<AtomicI64>,
    conflict_policy: Arc<Mutex<ConflictPolicy>>,
    conflict_lock: Arc<Mutex<()>>,
}

pub struct EngineHandle {
    commands: Sender<Command>,
    events: Receiver<EngineEvent>,
    join: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn create_task(&self, task: NewTask) -> Result<TaskId, EngineError> {
        let (reply, response) = crossbeam_channel::bounded(1);
        self.commands
            .send(Command::CreateTask { task, reply })
            .map_err(|_| EngineError::Stopped)?;
        response
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| EngineError::Timeout)?
            .map_err(EngineError::Engine)
    }

    pub fn start(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::Start(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn cancel_scan(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::CancelScan(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn cancel_task(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::CancelTask(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn resolve_conflict(
        &self,
        task_id: TaskId,
        entry_id: EntryId,
        policy: ConflictPolicy,
        apply_to_all: bool,
    ) -> Result<(), EngineError> {
        self.commands
            .send(Command::ResolveConflict {
                task_id,
                entry_id,
                policy,
                apply_to_all,
            })
            .map_err(|_| EngineError::Stopped)
    }

    pub fn load_targets(&self) -> Result<(), EngineError> {
        self.commands
            .send(Command::LoadTargets)
            .map_err(|_| EngineError::Stopped)
    }

    pub fn add_favorite(&self, path: PathBuf) -> Result<(), EngineError> {
        self.commands
            .send(Command::AddFavorite(path))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn remove_favorite(&self, path: PathBuf) -> Result<(), EngineError> {
        self.commands
            .send(Command::RemoveFavorite(path))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn retry_failed(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::RetryFailed(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn test(&self, sources: Vec<PathBuf>) -> Result<TaskId, EngineError> {
        let (reply, response) = crossbeam_channel::bounded(1);
        self.commands
            .send(Command::Test { sources, reply })
            .map_err(|_| EngineError::Stopped)?;
        response
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| EngineError::Timeout)?
            .map_err(EngineError::Engine)
    }

    pub fn verify(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::Verify(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn save_checksums(
        &self,
        task_id: TaskId,
        path: PathBuf,
        algorithm: HashAlgorithm,
        from_source: bool,
    ) -> Result<(), EngineError> {
        self.commands
            .send(Command::SaveChecksums {
                task_id,
                path,
                algorithm,
                from_source,
            })
            .map_err(|_| EngineError::Stopped)
    }

    pub fn verify_checksum_file(&self, task_id: TaskId, path: PathBuf) -> Result<(), EngineError> {
        self.verify_checksum_file_with_algorithm(task_id, path, None)
            .map(|_| ())
    }

    pub fn verify_checksum_file_with_algorithm(
        &self,
        task_id: TaskId,
        path: PathBuf,
        algorithm: Option<HashAlgorithm>,
    ) -> Result<ChecksumVerdict, EngineError> {
        self.verify_checksum_file_at(task_id, path, algorithm, None)
    }

    pub fn verify_checksum_file_at(
        &self,
        task_id: TaskId,
        path: PathBuf,
        algorithm: Option<HashAlgorithm>,
        root: Option<PathBuf>,
    ) -> Result<ChecksumVerdict, EngineError> {
        let (reply, response) = crossbeam_channel::bounded(1);
        self.commands
            .send(Command::VerifyChecksumFile {
                task_id,
                path,
                algorithm,
                root,
                reply,
            })
            .map_err(|_| EngineError::Stopped)?;
        response
            .recv_timeout(Duration::from_secs(120))
            .map_err(|_| EngineError::Timeout)?
            .map_err(EngineError::Engine)
    }

    pub fn export_report(
        &self,
        task_id: TaskId,
        path: PathBuf,
        format: ReportFormat,
        only_failed: bool,
    ) -> Result<(), EngineError> {
        self.commands
            .send(Command::ExportReport {
                task_id,
                path,
                format,
                only_failed,
            })
            .map_err(|_| EngineError::Stopped)
    }

    pub fn recover(&self) -> Result<(), EngineError> {
        self.commands
            .send(Command::Recover)
            .map_err(|_| EngineError::Stopped)
    }

    pub fn load_task(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::LoadTask(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn delete_task(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::DeleteTask(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn clear_history(&self) -> Result<(), EngineError> {
        self.commands
            .send(Command::ClearHistory)
            .map_err(|_| EngineError::Stopped)
    }

    pub fn load_preferences(&self) -> Result<(), EngineError> {
        self.commands
            .send(Command::LoadPreferences)
            .map_err(|_| EngineError::Stopped)
    }

    pub fn set_preferences(&self, preferences: Preferences) -> Result<(), EngineError> {
        self.commands
            .send(Command::SetPreferences(preferences))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn pause(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::Pause(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn resume(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::Resume(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn stop(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::Stop(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn skip_current(&self, id: TaskId) -> Result<(), EngineError> {
        self.commands
            .send(Command::SkipCurrent(id))
            .map_err(|_| EngineError::Stopped)
    }

    pub fn next_event(&self, timeout: Duration) -> Option<EngineEvent> {
        self.events.recv_timeout(timeout).ok()
    }

    pub fn wait_for_task_outcome(&self, task_id: TaskId, timeout: Duration) -> Option<TaskOutcome> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            match self.events.recv_timeout(remaining) {
                Ok(EngineEvent::TaskFinished {
                    task_id: finished,
                    outcome,
                }) if finished == task_id => return Some(outcome),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }

    pub fn drain_events(&self, max: usize) -> Vec<EngineEvent> {
        let mut events = Vec::new();
        for _ in 0..max {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => break,
            }
        }
        events
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub fn spawn(store: Store, _platform: Arc<dyn PlatformOps>) -> Result<EngineHandle, EngineError> {
    let (command_tx, command_rx) = unbounded();
    let (event_tx, event_rx) = unbounded();
    let (internal_tx, internal_rx) = unbounded();
    let keepalive = internal_tx.clone();
    let join = thread::Builder::new()
        .name("omnicopy-engine".to_string())
        .spawn(move || {
            let mut engine = Engine {
                store,
                commands: command_rx,
                events: event_tx,
                internal_tx,
                internal_rx,
                tasks: HashMap::new(),
                runners: HashMap::new(),
                conflicts: HashMap::new(),
                active: None,
                scanning: None,
                shutting_down: false,
                last_verdict: None,
            };
            engine.run();
            drop(keepalive);
        })?;
    Ok(EngineHandle {
        commands: command_tx,
        events: event_rx,
        join: Some(join),
    })
}

struct Engine {
    store: Store,
    commands: Receiver<Command>,
    events: Sender<EngineEvent>,
    internal_tx: Sender<Internal>,
    internal_rx: Receiver<Internal>,
    tasks: HashMap<TaskId, TaskControl>,
    runners: HashMap<TaskId, JoinHandle<()>>,
    conflicts: HashMap<EntryId, Sender<ConflictPolicy>>,
    active: Option<TaskId>,
    scanning: Option<TaskId>,
    shutting_down: bool,
    last_verdict: Option<ChecksumVerdict>,
}

impl Engine {
    fn run(&mut self) {
        loop {
            select! {
                recv(self.commands) -> message => match message {
                    Ok(Command::Shutdown) => {
                        self.shutting_down = true;
                        self.conflicts.clear();
                        let active = self.active;
                        let scanning = self.scanning;
                        for control in self.tasks.values() {
                            control.control.cancel.cancel();
                            control.control.pause.resume();
                        }
                        for (_, runner) in self.runners.drain() {
                            let _ = runner.join();
                        }
                        while let Ok(internal) = self.internal_rx.try_recv() {
                            if let Internal::EntryUpdated { task_id, entry } = internal {
                                self.persist_entry_update(task_id, &entry);
                            }
                        }
                        if let Some(task_id) = active {
                            let _ = self.store.set_task_state(task_id, TaskState::Paused);
                            let _ = self.store.reset_writing(task_id);
                        }
                        if let Some(task_id) = scanning {
                            let _ = self.store.set_task_state(task_id, TaskState::Cancelled);
                            let _ = self
                                .store
                                .set_task_error(task_id, Some("interrupted during scan"));
                            let _ = self
                                .store
                                .set_history_expiry(task_id, self.history_expiry());
                        }
                        let remaining: Vec<TaskId> = self.tasks.keys().copied().collect();
                        for task_id in remaining {
                            if Some(task_id) != active && Some(task_id) != scanning {
                                let _ = self.store.reset_writing(task_id);
                            }
                        }
                        break;
                    }
                    Ok(command) => self.handle_command(command),
                    Err(_) => break,
                },
                recv(self.internal_rx) -> message => {
                    if let Ok(internal) = message {
                        self.handle_internal(internal);
                    }
                }
            }
        }
    }

    fn handle_command(&mut self, command: Command) {
        match command {
            Command::CreateTask { task, reply } => self.create_task(task, reply),
            Command::Start(id) => self.start_task(id),
            Command::CancelScan(id) => {
                if let Some(control) = self.tasks.get(&id) {
                    control.control.cancel.cancel();
                    control.control.pause.resume();
                }
            }
            Command::CancelTask(id) => self.cancel_task(id),
            Command::LoadTask(id) => self.load_task(id),
            Command::DeleteTask(id) => self.delete_task(id),
            Command::ClearHistory => self.clear_history(),
            Command::LoadPreferences => self.load_preferences(),
            Command::SetPreferences(preferences) => self.set_preferences(preferences),
            Command::ResolveConflict {
                task_id,
                entry_id,
                policy,
                apply_to_all,
            } => self.resolve_conflict(task_id, entry_id, policy, apply_to_all),
            Command::RetryFailed(id) => self.retry_failed(id),
            Command::LoadTargets => self.emit_targets(),
            Command::AddFavorite(path) => {
                let _ = self.store.add_favorite(&path, now_ms());
                self.emit_targets();
            }
            Command::RemoveFavorite(path) => {
                let _ = self.store.remove_favorite(&path);
                self.emit_targets();
            }
            Command::Test { sources, reply } => self.test_sources(sources, reply),
            Command::Verify(id) => self.verify_task(id),
            Command::SaveChecksums {
                task_id,
                path,
                algorithm,
                from_source,
            } => self.save_checksums(task_id, path, algorithm, from_source),
            Command::VerifyChecksumFile {
                task_id,
                path,
                algorithm,
                root,
                reply,
            } => {
                self.verify_checksum_file_with(task_id, path, algorithm, root);
                let _ = reply.send(Ok(self.last_verdict.unwrap_or_default()));
            }
            Command::ExportReport {
                task_id,
                path,
                format,
                only_failed,
            } => self.export_report(task_id, path, format, only_failed),
            Command::Recover => self.recover(),
            Command::Pause(id) => self.pause_task(id),
            Command::Resume(id) => self.resume_task(id),
            Command::Stop(id) => self.stop_task(id),
            Command::SkipCurrent(id) => self.skip_current(id),
            Command::Shutdown => {}
        }
    }

    fn create_task(&mut self, task: NewTask, reply: Sender<Result<TaskId, String>>) {
        if task.targets.is_empty() && task.kind != TaskKind::Test {
            let _ = reply.send(Err("a task needs at least one target".to_string()));
            return;
        }
        let order = if task.kind == TaskKind::Test {
            TaskKind::Copy
        } else {
            task.kind
        };
        self.insert_task(task, order, reply);
    }

    fn insert_task(
        &mut self,
        request: NewTask,
        stored_kind: TaskKind,
        reply: Sender<Result<TaskId, String>>,
    ) {
        let task = NewTask {
            kind: stored_kind,
            ..request
        };
        let created = match self.store.create_task(&task) {
            Ok(created) => created,
            Err(error) => {
                tracing::error!("could not create task: {error}");
                let _ = reply.send(Err(error.to_string()));
                return;
            }
        };
        let _ = reply.send(Ok(created.id));
        self.tasks.insert(
            created.id,
            TaskControl {
                control: CopyControl::default(),
                targets: created.targets,
                start_requested: false,
                skip_target: Arc::new(AtomicI64::new(-1)),
                current_entry: Arc::new(AtomicI64::new(-1)),
                conflict_policy: Arc::new(Mutex::new(task.options.collision_policy)),
                conflict_lock: Arc::new(Mutex::new(())),
            },
        );
        self.emit(EngineEvent::TaskCreated {
            task_id: created.id,
            state: TaskState::Queued,
        });
        self.emit_task_list();
        self.start_next();
    }

    fn start_next(&mut self) {
        if self.shutting_down || self.active.is_some() || self.scanning.is_some() {
            return;
        }
        if self.store.has_paused_tasks().unwrap_or(false) {
            return;
        }
        let next = self
            .store
            .queued_tasks()
            .ok()
            .and_then(|tasks| tasks.first().map(|task| task.id));
        if let Some(task_id) = next
            && self
                .store
                .entries(task_id)
                .map(|entries| {
                    entries.is_empty() || entries.iter().any(|entry| entry.status.needs_work())
                })
                .unwrap_or(true)
        {
            self.begin_scan(task_id);
        }
    }

    fn begin_scan(&mut self, task_id: TaskId) {
        if self.shutting_down
            || self.active.is_some()
            || self.scanning.is_some()
            || self.store.has_paused_tasks().unwrap_or(false)
        {
            return;
        }
        let has_entries = self
            .store
            .entries(task_id)
            .map(|entries| !entries.is_empty())
            .unwrap_or(false);
        if has_entries {
            self.start_runner(task_id);
            return;
        }
        let task = match self.store.task(task_id) {
            Ok(task) => task,
            Err(_) => return,
        };
        if task.state != TaskState::Queued {
            return;
        }
        let _ = self.store.set_task_state(task_id, TaskState::Scanning);
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: TaskState::Scanning,
        });
        self.scanning = Some(task_id);
        let new_task = NewTask {
            kind: task.kind,
            sources: task.sources,
            targets: task.targets,
            options: task.options,
            path_mode: task.path_mode,
        };
        self.spawn_scan(task_id, new_task);
    }

    fn spawn_scan(&mut self, task_id: TaskId, task: NewTask) {
        let target = task
            .targets
            .first()
            .cloned()
            .or_else(|| {
                task.sources
                    .first()
                    .and_then(|source| source.parent().map(Path::to_path_buf))
            })
            .unwrap_or_default();
        let sources = task.sources;
        let mode = task.path_mode;
        let cancel = self
            .tasks
            .get(&task_id)
            .map(|control| control.control.cancel.clone())
            .unwrap_or_default();
        let tx = self.internal_tx.clone();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let result = scan_task(&sources, &target, mode, &cancel, |totals| {
                let _ = progress_tx.send(Internal::ScanProgress {
                    task_id,
                    files: totals.files,
                    bytes: totals.bytes,
                });
            });
            let _ = tx.send(Internal::ScanDone { task_id, result });
        });
    }

    fn start_task(&mut self, task_id: TaskId) {
        let state = self.store.task(task_id).map(|task| task.state);
        match state {
            Ok(TaskState::Queued) => self.begin_scan(task_id),
            Ok(TaskState::Paused) if self.active.is_none() && self.scanning.is_none() => {
                self.start_runner(task_id);
            }
            Ok(TaskState::Scanning) => {}
            _ => {}
        }
    }

    fn pause_task(&mut self, task_id: TaskId) {
        if self.active != Some(task_id) {
            return;
        }
        if let Some(control) = self.tasks.get(&task_id) {
            control.control.pause.pause();
        }
        let _ = self.store.set_task_state(task_id, TaskState::Paused);
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: TaskState::Paused,
        });
    }

    fn resume_task(&mut self, task_id: TaskId) {
        if self.active == Some(task_id) {
            if let Some(control) = self.tasks.get(&task_id) {
                control.control.pause.resume();
            }
            let _ = self.store.set_task_state(task_id, TaskState::Running);
            self.emit(EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Running,
            });
            return;
        }
        if self.active.is_some() || self.scanning.is_some() {
            return;
        }
        let state = self.store.task(task_id).map(|task| task.state);
        if matches!(state, Ok(TaskState::Paused)) {
            self.start_runner(task_id);
        }
    }

    fn recover(&mut self) {
        if self.active.is_some() || self.scanning.is_some() {
            return;
        }
        let _ = self.store.purge_history(now_ms());
        let tasks = self.store.recoverable_tasks().unwrap_or_default();
        let mut changed: Vec<(TaskId, TaskState)> = Vec::new();
        let mut cancelled: Vec<TaskId> = Vec::new();
        for task in tasks {
            let _ = self.store.reset_writing(task.id);
            let new_state = match task.state {
                TaskState::Scanning => TaskState::Cancelled,
                TaskState::Running | TaskState::Stopping => TaskState::Paused,
                state => state,
            };
            if new_state != task.state {
                let _ = self.store.set_task_state(task.id, new_state);
                changed.push((task.id, new_state));
            }
            if new_state == TaskState::Cancelled {
                let _ = self
                    .store
                    .set_task_error(task.id, Some("interrupted during scan"));
                let _ = self
                    .store
                    .set_history_expiry(task.id, self.history_expiry());
                cancelled.push(task.id);
            }
            if matches!(new_state, TaskState::Paused | TaskState::Queued)
                && !self.tasks.contains_key(&task.id)
            {
                let targets = self.store.targets(task.id).unwrap_or_default();
                self.tasks.insert(
                    task.id,
                    TaskControl {
                        control: CopyControl::default(),
                        targets,
                        start_requested: false,
                        skip_target: Arc::new(AtomicI64::new(-1)),
                        current_entry: Arc::new(AtomicI64::new(-1)),
                        conflict_policy: Arc::new(Mutex::new(task.options.collision_policy)),
                        conflict_lock: Arc::new(Mutex::new(())),
                    },
                );
            }
        }
        for (task_id, state) in changed {
            self.emit(EngineEvent::TaskStateChanged { task_id, state });
        }
        for task_id in cancelled {
            self.emit(EngineEvent::TaskFinished {
                task_id,
                outcome: TaskOutcome::Cancelled,
            });
        }
        self.emit_task_list();
        self.start_next();
    }

    fn load_task(&mut self, task_id: TaskId) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        let entries = self.store.entries(task_id).unwrap_or_default();
        self.emit(EngineEvent::TaskSelected { task_id });
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: task.state,
        });
        self.emit(EngineEvent::EntriesLoaded {
            task_id,
            entries: entries.iter().map(snapshot_of).collect(),
        });
    }

    fn delete_task(&mut self, task_id: TaskId) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        if !task.state.is_terminal() {
            return;
        }
        let _ = self.store.delete_task(task_id);
        self.emit_task_list();
    }

    fn clear_history(&mut self) {
        let _ = self.store.clear_history();
        self.emit_task_list();
    }

    fn load_preferences(&mut self) {
        if let Ok(preferences) = self.store.preferences() {
            self.emit(EngineEvent::PreferencesChanged { preferences });
        }
    }

    fn set_preferences(&mut self, preferences: Preferences) {
        match self.store.set_preferences(&preferences) {
            Ok(()) => self.emit(EngineEvent::PreferencesChanged { preferences }),
            Err(error) => self.emit(EngineEvent::LogLine {
                task_id: 0,
                line: format!("could not save preferences: {error}"),
            }),
        }
    }

    fn resolve_conflict(
        &mut self,
        task_id: TaskId,
        entry_id: EntryId,
        policy: ConflictPolicy,
        apply_to_all: bool,
    ) {
        let Some(reply) = self.conflicts.remove(&entry_id) else {
            return;
        };
        let effective = if apply_to_all {
            if let Some(control) = self.tasks.get(&task_id) {
                *control.conflict_policy.lock().unwrap() = policy;
            }
            if let Ok(mut task) = self.store.task(task_id) {
                task.options.collision_policy = policy;
                let _ = self.store.set_task_options(task_id, &task.options);
            }
            policy
        } else {
            policy
        };
        let _ = reply.send(effective);
    }

    fn test_sources(&mut self, sources: Vec<PathBuf>, reply: Sender<Result<TaskId, String>>) {
        let task = NewTask {
            kind: TaskKind::Test,
            sources,
            targets: Vec::new(),
            options: Preferences::default().copy_options(),
            path_mode: PathMode::AppendName,
        };
        self.insert_task(task, TaskKind::Test, reply);
    }

    fn verify_task(&mut self, task_id: TaskId) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        if !task.state.is_terminal() {
            return;
        }
        let _ = self.store.set_task_kind(task_id, TaskKind::Verify);
        let _ = self.store.reset_verify_entries(task_id);
        let targets = self.store.targets(task_id).unwrap_or_default();
        self.tasks.insert(
            task_id,
            TaskControl {
                control: CopyControl::default(),
                targets,
                start_requested: false,
                skip_target: Arc::new(AtomicI64::new(-1)),
                current_entry: Arc::new(AtomicI64::new(-1)),
                conflict_policy: Arc::new(Mutex::new(task.options.collision_policy)),
                conflict_lock: Arc::new(Mutex::new(())),
            },
        );
        let _ = self.store.set_task_state(task_id, TaskState::Queued);
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: TaskState::Queued,
        });
        self.emit_task_list();
        self.start_next();
    }

    fn retry_failed(&mut self, task_id: TaskId) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        if !task.state.is_terminal() {
            return;
        }
        let changed = self.store.retry_failed(task_id).unwrap_or(0);
        if changed == 0 {
            return;
        }
        let _ = self.store.set_task_state(task_id, TaskState::Queued);
        let _ = self.store.set_task_error(task_id, None);
        let targets = self.store.targets(task_id).unwrap_or_default();
        self.tasks.insert(
            task_id,
            TaskControl {
                control: CopyControl::default(),
                targets,
                start_requested: false,
                skip_target: Arc::new(AtomicI64::new(-1)),
                current_entry: Arc::new(AtomicI64::new(-1)),
                conflict_policy: Arc::new(Mutex::new(task.options.collision_policy)),
                conflict_lock: Arc::new(Mutex::new(())),
            },
        );
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: TaskState::Queued,
        });
        self.emit_task_list();
        self.start_next();
    }

    fn export_report(
        &mut self,
        task_id: TaskId,
        path: PathBuf,
        format: ReportFormat,
        only_failed: bool,
    ) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        let entries = self.store.entries(task_id).unwrap_or_default();
        match write_report(&path, &task, &entries, format, only_failed) {
            Ok(()) => self.emit(EngineEvent::LogLine {
                task_id,
                line: format!("report written to {}", path.display()),
            }),
            Err(error) => self.emit(EngineEvent::LogLine {
                task_id,
                line: format!("could not write report: {error}"),
            }),
        }
    }

    fn cancel_task(&mut self, task_id: TaskId) {
        if self.active == Some(task_id) {
            self.stop_task(task_id);
            return;
        }
        let state = self.store.task(task_id).map(|task| task.state).ok();
        match state {
            Some(TaskState::Queued | TaskState::Paused) => {
                self.finish_task(task_id, TaskOutcome::Cancelled, None);
            }
            Some(TaskState::Scanning) => {
                if let Some(control) = self.tasks.get(&task_id) {
                    control.control.cancel.cancel();
                    control.control.pause.resume();
                }
                let _ = self.store.set_task_state(task_id, TaskState::Stopping);
                self.emit(EngineEvent::TaskStateChanged {
                    task_id,
                    state: TaskState::Stopping,
                });
            }
            _ => {}
        }
    }

    fn stop_task(&mut self, task_id: TaskId) {
        self.conflicts.clear();
        let state = self.store.task(task_id).map(|task| task.state).ok();
        match state {
            Some(TaskState::Scanning) => {
                if let Some(control) = self.tasks.get(&task_id) {
                    control.control.cancel.cancel();
                    control.control.pause.resume();
                }
                let _ = self.store.set_task_state(task_id, TaskState::Stopping);
                self.emit(EngineEvent::TaskStateChanged {
                    task_id,
                    state: TaskState::Stopping,
                });
            }
            Some(TaskState::Running | TaskState::Paused) if self.active == Some(task_id) => {
                if let Some(control) = self.tasks.get(&task_id) {
                    control.control.cancel.cancel();
                    control.control.pause.resume();
                }
                let _ = self.store.set_task_state(task_id, TaskState::Stopping);
                self.emit(EngineEvent::TaskStateChanged {
                    task_id,
                    state: TaskState::Stopping,
                });
            }
            _ => {}
        }
    }

    fn skip_current(&mut self, task_id: TaskId) {
        if let Some(control) = self.tasks.get(&task_id) {
            let current = control.current_entry.load(Ordering::Relaxed);
            if current >= 0 {
                control.skip_target.store(current, Ordering::Relaxed);
            }
        }
    }

    fn start_runner(&mut self, task_id: TaskId) {
        if self.shutting_down || self.active.is_some() {
            return;
        }
        let Some(control) = self.tasks.get(&task_id) else {
            return;
        };
        let task = match self.store.task(task_id) {
            Ok(task) => task,
            Err(_) => return,
        };
        let entries = match self.store.entries(task_id) {
            Ok(entries) => entries,
            Err(_) => return,
        };
        let copy_control = control.control.clone();
        let skip_target = control.skip_target.clone();
        let current_entry = control.current_entry.clone();
        let conflict_policy = control.conflict_policy.clone();
        let conflict_lock = control.conflict_lock.clone();
        let tx = self.internal_tx.clone();
        if let Some(control) = self.tasks.get_mut(&task_id) {
            control.start_requested = false;
        }
        let _ = self.store.set_task_state(task_id, TaskState::Running);
        self.emit(EngineEvent::TaskStateChanged {
            task_id,
            state: TaskState::Running,
        });
        self.active = Some(task_id);
        let handle = thread::spawn(move || {
            run_entries(
                task_id,
                task,
                entries,
                copy_control,
                skip_target,
                current_entry,
                conflict_policy,
                conflict_lock,
                tx,
            )
        });
        self.runners.insert(task_id, handle);
    }

    fn save_checksums(
        &mut self,
        task_id: TaskId,
        path: PathBuf,
        algorithm: HashAlgorithm,
        from_source: bool,
    ) {
        let Ok(task) = self.store.task(task_id) else {
            return;
        };
        let entries = self.store.entries(task_id).unwrap_or_default();
        let root = match (from_source, task.sources.first(), task.targets.first()) {
            (true, Some(source), _) => task
                .sources
                .first()
                .and_then(|source| source.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| source.clone()),
            (false, _, Some(target)) => target.clone(),
            _ => PathBuf::new(),
        };
        let mut lines = Vec::new();
        for entry in entries.iter().filter(|entry| entry.kind == EntryKind::File) {
            let relative = entry
                .relative_path
                .strip_prefix(&root)
                .map(Path::to_path_buf)
                .unwrap_or_else(|_| entry.relative_path.clone());
            let hash = if from_source {
                hash_file(
                    &entry.source_path,
                    algorithm,
                    &CopyControl::default().cancel,
                    |_| {},
                )
                .ok()
            } else {
                entry.source_hash.clone()
            };
            if let Some(hash) = hash {
                lines.push((hash, relative.display().to_string()));
            }
        }
        match fs::write(&path, checksum::render(algorithm, &lines)) {
            Ok(()) => {
                let _ = self.store.set_checksum_file(task_id, algorithm, &path);
                self.emit(EngineEvent::LogLine {
                    task_id,
                    line: format!(
                        "checksums written to {} ({} files)",
                        path.display(),
                        lines.len()
                    ),
                });
            }
            Err(error) => self.emit(EngineEvent::LogLine {
                task_id,
                line: format!("could not write checksums: {error}"),
            }),
        }
    }

    fn verify_checksum_file_with(
        &mut self,
        task_id: TaskId,
        path: PathBuf,
        algorithm: Option<HashAlgorithm>,
        root: Option<PathBuf>,
    ) {
        let root = root
            .or_else(|| {
                self.store
                    .task(task_id)
                    .ok()
                    .and_then(|task| task.targets.first().cloned())
            })
            .unwrap_or_default();
        match checksum::verify_file_at(&path, &root, algorithm) {
            Ok(verdict) => {
                self.last_verdict = Some(verdict);
                self.emit(EngineEvent::LogLine {
                    task_id,
                    line: format!(
                        "checksum verification: {} checked, {} mismatched, {} missing",
                        verdict.checked, verdict.mismatched, verdict.missing
                    ),
                });
            }
            Err(error) => {
                self.last_verdict = Some(ChecksumVerdict {
                    parse_error: true,
                    ..ChecksumVerdict::default()
                });
                self.emit(EngineEvent::LogLine {
                    task_id,
                    line: format!("invalid checksum file: {error}"),
                });
            }
        }
    }

    fn persist_entry_update(&mut self, task_id: TaskId, snapshot: &EntrySnapshot) {
        if !snapshot.targets.is_empty() {
            for target in &snapshot.targets {
                let _ = self.store.set_target_state(
                    snapshot.id,
                    target.target_id,
                    target.status,
                    target.target_hash.as_deref(),
                    target.error_message.as_deref(),
                );
            }
            let _ = self.store.set_entry_status(
                snapshot.id,
                snapshot.status,
                snapshot.error_message.as_deref(),
            );
            if let Some(hash) = &snapshot.source_hash {
                let _ = self.store.set_entry_hash(snapshot.id, hash);
            }
            return;
        }
        let target_id = self
            .tasks
            .get(&task_id)
            .and_then(|control| control.targets.first())
            .map(|target| target.id);
        let _ = self.store.set_entry_status(
            snapshot.id,
            snapshot.status,
            snapshot.error_message.as_deref(),
        );
        if let Some(hash) = &snapshot.source_hash {
            let _ = self.store.set_entry_hash(snapshot.id, hash);
        }
        if let Some(target_id) = target_id
            && snapshot.status != EntryStatus::ScanError
        {
            let target_valid = matches!(
                snapshot.status,
                EntryStatus::Pending
                    | EntryStatus::Writing
                    | EntryStatus::Copied
                    | EntryStatus::Verified
                    | EntryStatus::Skipped
                    | EntryStatus::Error
                    | EntryStatus::Mismatch
                    | EntryStatus::Deleted
            );
            if target_valid {
                let _ = self.store.set_target_state(
                    snapshot.id,
                    target_id,
                    snapshot.status,
                    snapshot.target_hash.as_deref(),
                    snapshot.error_message.as_deref(),
                );
            }
        }
    }

    fn handle_internal(&mut self, internal: Internal) {
        match internal {
            Internal::ScanProgress {
                task_id,
                files,
                bytes,
            } => {
                self.emit(EngineEvent::ScanProgress {
                    task_id,
                    files,
                    bytes,
                });
            }
            Internal::ScanDone { task_id, result } => self.handle_scan_done(task_id, result),
            Internal::LogLine { task_id, line } => {
                self.emit(EngineEvent::LogLine { task_id, line })
            }
            Internal::EntryUpdated {
                task_id,
                entry: snapshot,
            } => {
                self.persist_entry_update(task_id, &snapshot);
                self.emit(EngineEvent::EntryUpdated {
                    task_id,
                    entry: snapshot,
                });
            }
            Internal::ConflictRequested {
                task_id,
                entry_id,
                incoming,
                existing,
                reply,
            } => {
                let cancel_requested = self
                    .tasks
                    .get(&task_id)
                    .map(|control| control.control.cancel.is_cancelled())
                    .unwrap_or(true);
                let state_cancelled = self
                    .store
                    .task(task_id)
                    .map(|task| {
                        matches!(
                            task.state,
                            TaskState::Stopping
                                | TaskState::Cancelled
                                | TaskState::Done
                                | TaskState::Failed
                        )
                    })
                    .unwrap_or(true);
                if cancel_requested || state_cancelled {
                    let _ = reply.send(ConflictPolicy::Skip);
                    return;
                }
                self.conflicts.insert(entry_id, reply);
                self.emit(EngineEvent::ConflictRequested {
                    task_id,
                    entry_id,
                    incoming,
                    existing,
                });
            }
            Internal::EntryDestRenamed {
                task_id,
                entry_id,
                target_id,
                dest_path,
            } => {
                let _ = self
                    .store
                    .set_target_dest_path(entry_id, target_id, &dest_path);
                self.emit(EngineEvent::EntryDestRenamed {
                    task_id,
                    entry_id,
                    dest_path,
                });
            }
            Internal::Progress {
                task_id,
                bytes_done,
                bytes_total,
                files_done,
                files_skipped,
                files_failed,
                speed_bps,
                eta_secs,
                workers,
            } => {
                self.emit(EngineEvent::Progress {
                    task_id,
                    bytes_done,
                    bytes_total,
                    files_done,
                    files_skipped,
                    files_failed,
                    speed_bps,
                    eta_secs,
                    workers,
                });
            }
            Internal::Finished {
                task_id,
                outcome,
                error,
            } => self.finish_task(task_id, outcome, error),
        }
    }

    fn handle_scan_done(&mut self, task_id: TaskId, result: Result<Scanned, ScanError>) {
        if let Some(control) = self.tasks.get(&task_id)
            && control.control.cancel.is_cancelled()
        {
            self.finish_task(task_id, TaskOutcome::Cancelled, None);
            return;
        }
        match result {
            Ok(scanned) => {
                let totals = scanned.totals;
                let targets = self
                    .tasks
                    .get(&task_id)
                    .map(|control| control.targets.clone())
                    .unwrap_or_default();
                if let Err(error) = self
                    .store
                    .insert_entries(task_id, &targets, &scanned.entries)
                {
                    tracing::error!("could not persist scan: {error}");
                    self.scanning = None;
                    self.finish_task(task_id, TaskOutcome::Failed, Some(error.to_string()));
                    return;
                }
                let _ = self.store.set_task_totals(task_id, totals);
                self.scanning = None;
                let entries = self.store.entries(task_id).unwrap_or_default();
                let snapshots: Vec<EntrySnapshot> = entries.iter().map(snapshot_of).collect();
                self.emit(EngineEvent::EntriesLoaded {
                    task_id,
                    entries: snapshots,
                });
                self.emit(EngineEvent::ScanProgress {
                    task_id,
                    files: totals.files,
                    bytes: totals.bytes,
                });
                self.start_runner(task_id);
            }
            Err(ScanError::Cancelled) => {
                self.scanning = None;
                self.finish_task(task_id, TaskOutcome::Cancelled, None);
            }
            Err(error) => {
                self.scanning = None;
                self.finish_task(task_id, TaskOutcome::Failed, Some(error.to_string()));
            }
        }
    }

    fn finish_task(&mut self, task_id: TaskId, outcome: TaskOutcome, error: Option<String>) {
        if self.shutting_down {
            return;
        }
        let state = match outcome {
            TaskOutcome::Success | TaskOutcome::CompletedWithErrors => TaskState::Done,
            TaskOutcome::Cancelled => TaskState::Cancelled,
            TaskOutcome::Failed => TaskState::Failed,
        };
        let targets_for_recent = self
            .store
            .task(task_id)
            .map(|task| task.targets)
            .unwrap_or_default();
        let expires_at = self.history_expiry();
        let _ = self.store.set_history_expiry(task_id, expires_at);
        let _ = self.store.set_task_state(task_id, state);
        if let Some(runner) = self.runners.remove(&task_id) {
            let _ = runner.join();
        }
        self.tasks.remove(&task_id);
        if self.active == Some(task_id) {
            self.active = None;
        }
        if self.scanning == Some(task_id) {
            self.scanning = None;
        }
        if let Some(error) = error.or_else(|| {
            (outcome == TaskOutcome::CompletedWithErrors).then(|| "some files failed".to_string())
        }) {
            let _ = self.store.set_task_error(task_id, Some(&error));
            self.emit(EngineEvent::LogLine {
                task_id,
                line: error,
            });
        }
        for target in &targets_for_recent {
            let _ = self.store.remember_recent(target.clone(), now_ms());
        }
        self.emit(EngineEvent::TaskStateChanged { task_id, state });
        self.emit(EngineEvent::TaskFinished { task_id, outcome });
        self.emit_task_list();
        self.emit_targets();
        self.start_next();
    }

    fn history_expiry(&self) -> Option<i64> {
        let days = self
            .store
            .preferences()
            .map(|preferences| preferences.history_days)
            .unwrap_or(7);
        if days > 0 {
            Some(now_ms() + i64::from(days) * 86_400_000)
        } else {
            None
        }
    }

    fn emit_targets(&self) {
        let favorites = self.store.favorites().unwrap_or_default();
        let recents = self.store.recents().unwrap_or_default();
        self.emit(EngineEvent::Targets { favorites, recents });
    }

    fn emit_task_list(&self) {
        let tasks = self
            .store
            .all_tasks()
            .unwrap_or_default()
            .into_iter()
            .map(|task| TaskSummary {
                id: task.id,
                state: task.state,
                sources: task.sources,
                targets: task.targets,
                totals: task.totals,
                created_at: task.created_at,
            })
            .collect();
        self.emit(EngineEvent::TaskList { tasks });
        self.emit_queue_state();
    }

    fn emit_queue_state(&self) {
        let busy = self.active.is_some()
            || self.scanning.is_some()
            || self.store.has_queued_tasks().unwrap_or(false);
        self.emit(EngineEvent::QueueIdle { idle: !busy });
    }

    fn emit(&self, event: EngineEvent) {
        if std::env::var_os("OMNICOPY_DEBUG_EVENTS").is_some() {
            eprintln!("{event:?}");
        }
        let _ = self.events.send(event);
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn file_meta(metadata: &fs::Metadata) -> FileMeta {
    FileMeta {
        size: metadata.len(),
        modified_ms: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64),
    }
}

fn run_test_entries(
    task_id: TaskId,
    entries: &[StoredEntry],
    control: &CopyControl,
    algorithm: HashAlgorithm,
    tx: &Sender<Internal>,
) {
    let mut failed = 0u32;
    let mut done = 0u32;
    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::File) {
        if control.cancel.is_cancelled() {
            let _ = tx.send(Internal::Finished {
                task_id,
                outcome: TaskOutcome::Cancelled,
                error: None,
            });
            return;
        }
        match hash_file(&entry.source_path, algorithm, &control.cancel, |_| {}) {
            Ok(hash) => {
                done += 1;
                let _ = tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(entry, EntryStatus::Tested, Some(hash), None, None),
                });
            }
            Err(error) => {
                failed += 1;
                let _ = tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(
                        entry,
                        EntryStatus::Error,
                        None,
                        None,
                        Some(error.to_string()),
                    ),
                });
            }
        }
    }
    let outcome = if failed > 0 {
        TaskOutcome::CompletedWithErrors
    } else {
        TaskOutcome::Success
    };
    let _ = tx.send(Internal::Finished {
        task_id,
        outcome,
        error: (failed > 0).then(|| format!("{failed} files could not be read")),
    });
    let _ = done;
}

fn run_test_sources(
    task_id: TaskId,
    task: &TaskRecord,
    control: &CopyControl,
    tx: &Sender<Internal>,
) {
    let mut failed = 0u32;
    let mut seen = std::collections::HashSet::new();
    for root in &task.sources {
        let scan_target = root.parent().unwrap_or(std::path::Path::new("."));
        let scanned = match scan_task(
            std::slice::from_ref(root),
            scan_target,
            task.path_mode,
            &control.cancel,
            |_| {},
        ) {
            Ok(scanned) => scanned,
            Err(error) => {
                failed += 1;
                let _ = tx.send(Internal::LogLine {
                    task_id,
                    line: error.to_string(),
                });
                continue;
            }
        };
        for entry in scanned
            .entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::File)
        {
            if control.cancel.is_cancelled() {
                let _ = tx.send(Internal::Finished {
                    task_id,
                    outcome: TaskOutcome::Cancelled,
                    error: None,
                });
                return;
            }
            if !seen.insert(entry.source_path.clone()) {
                continue;
            }
            let stored = StoredEntry {
                id: 0,
                task_id,
                source_root: entry.source_root.clone(),
                source_path: entry.source_path.clone(),
                relative_path: entry.relative_path.clone(),
                kind: entry.kind,
                size: entry.size,
                mtime_ms: entry.mtime_ms,
                status: EntryStatus::Pending,
                source_hash: None,
                error_message: None,
                targets: Vec::new(),
                target_roots: Vec::new(),
            };
            match hash_file(
                &entry.source_path,
                task.options.algorithm,
                &control.cancel,
                |_| {},
            ) {
                Ok(hash) => {
                    let _ = tx.send(Internal::EntryUpdated {
                        task_id,
                        entry: updated_snapshot(
                            &stored,
                            EntryStatus::Tested,
                            Some(hash),
                            None,
                            None,
                        ),
                    });
                }
                Err(error) => {
                    failed += 1;
                    let _ = tx.send(Internal::EntryUpdated {
                        task_id,
                        entry: updated_snapshot(
                            &stored,
                            EntryStatus::Error,
                            None,
                            None,
                            Some(error.to_string()),
                        ),
                    });
                }
            }
        }
    }
    let outcome = if failed > 0 {
        TaskOutcome::CompletedWithErrors
    } else {
        TaskOutcome::Success
    };
    let _ = tx.send(Internal::Finished {
        task_id,
        outcome,
        error: (failed > 0).then(|| format!("{failed} items could not be read")),
    });
}

fn run_verify(
    task_id: TaskId,
    entries: &[StoredEntry],
    control: &CopyControl,
    algorithm: HashAlgorithm,
    tx: &Sender<Internal>,
) {
    let mut failed = 0u32;
    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::File) {
        if control.cancel.is_cancelled() {
            let _ = tx.send(Internal::Finished {
                task_id,
                outcome: TaskOutcome::Cancelled,
                error: None,
            });
            return;
        }
        let Some(expected) = entry.source_hash.clone() else {
            failed += 1;
            let _ = tx.send(Internal::EntryUpdated {
                task_id,
                entry: updated_snapshot(
                    entry,
                    EntryStatus::Error,
                    None,
                    None,
                    Some("no source hash to compare".to_string()),
                ),
            });
            continue;
        };
        let mut target_results = Vec::new();
        for target in &entry.targets {
            match verify_file(&target.dest_path, &expected, algorithm, &control.cancel) {
                Ok(true) => target_results.push(TargetResult {
                    target_id: target.target_id,
                    dest_path: target.dest_path.clone(),
                    status: EntryStatus::Verified,
                    hash: Some(expected.clone()),
                    error: None,
                }),
                Ok(false) => {
                    let actual =
                        hash_file(&target.dest_path, algorithm, &control.cancel, |_| {}).ok();
                    target_results.push(TargetResult {
                        target_id: target.target_id,
                        dest_path: target.dest_path.clone(),
                        status: EntryStatus::Mismatch,
                        hash: actual,
                        error: Some("hash mismatch".to_string()),
                    });
                }
                Err(error) => target_results.push(TargetResult {
                    target_id: target.target_id,
                    dest_path: target.dest_path.clone(),
                    status: EntryStatus::Error,
                    hash: None,
                    error: Some(error.to_string()),
                }),
            }
        }
        if target_results.is_empty() {
            failed += 1;
            continue;
        }
        let verified = target_results
            .iter()
            .filter(|result| result.status == EntryStatus::Verified)
            .count();
        let status = if verified == target_results.len() {
            EntryStatus::Verified
        } else if verified > 0 {
            EntryStatus::Partial
        } else if target_results
            .iter()
            .any(|result| result.status == EntryStatus::Mismatch)
        {
            EntryStatus::Mismatch
        } else {
            EntryStatus::Error
        };
        if status != EntryStatus::Verified {
            failed += 1;
        }
        let mut snapshot = updated_snapshot(
            entry,
            status,
            Some(expected),
            target_results.iter().find_map(|result| result.hash.clone()),
            target_results
                .iter()
                .find_map(|result| result.error.clone()),
        );
        snapshot.targets = target_results
            .iter()
            .map(|result| TargetSnapshot {
                target_id: result.target_id,
                dest_path: result.dest_path.clone(),
                status: result.status,
                target_hash: result.hash.clone(),
                error_message: result.error.clone(),
            })
            .collect();
        let _ = tx.send(Internal::EntryUpdated {
            task_id,
            entry: snapshot,
        });
    }
    let outcome = if failed > 0 {
        TaskOutcome::CompletedWithErrors
    } else {
        TaskOutcome::Success
    };
    let _ = tx.send(Internal::Finished {
        task_id,
        outcome,
        error: None,
    });
}

fn snapshot_of(entry: &StoredEntry) -> EntrySnapshot {
    EntrySnapshot {
        id: entry.id,
        relative_path: entry.relative_path.clone(),
        kind: entry.kind,
        size: entry.size,
        status: entry.status,
        source_hash: entry.source_hash.clone(),
        target_hash: entry
            .targets
            .first()
            .and_then(|target| target.target_hash.clone()),
        error_message: entry.error_message.clone(),
        targets: entry
            .targets
            .iter()
            .map(|target| TargetSnapshot {
                target_id: target.target_id,
                dest_path: target.dest_path.clone(),
                status: target.status,
                target_hash: target.target_hash.clone(),
                error_message: target.error_message.clone(),
            })
            .collect(),
    }
}

fn updated_snapshot(
    entry: &StoredEntry,
    status: EntryStatus,
    source_hash: Option<String>,
    target_hash: Option<String>,
    error: Option<String>,
) -> EntrySnapshot {
    EntrySnapshot {
        id: entry.id,
        relative_path: entry.relative_path.clone(),
        kind: entry.kind,
        size: entry.size,
        status,
        source_hash,
        target_hash,
        error_message: error,
        targets: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_entries(
    task_id: TaskId,
    task: TaskRecord,
    entries: Vec<StoredEntry>,
    control: CopyControl,
    skip_target: Arc<AtomicI64>,
    current_entry: Arc<AtomicI64>,
    conflict_policy: Arc<Mutex<ConflictPolicy>>,
    conflict_lock: Arc<Mutex<()>>,
    tx: Sender<Internal>,
) {
    if task.kind == TaskKind::Test && task.targets.is_empty() {
        run_test_sources(task_id, &task, &control, &tx);
        return;
    }
    if task.kind == TaskKind::Test {
        run_test_entries(task_id, &entries, &control, task.options.algorithm, &tx);
        return;
    }
    if task.kind == TaskKind::Verify {
        run_verify(task_id, &entries, &control, task.options.algorithm, &tx);
        return;
    }
    let mut failed = 0u32;

    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::Dir) {
        if control.cancel.is_cancelled() {
            break;
        }
        if entry.error_message.is_some() || entry.status == EntryStatus::ScanError {
            failed += 1;
            continue;
        }
        let mut dir_results = Vec::new();
        for target in &entry.targets {
            match fs::create_dir_all(&target.dest_path) {
                Ok(()) => dir_results.push(TargetResult {
                    target_id: target.target_id,
                    dest_path: target.dest_path.clone(),
                    status: EntryStatus::Copied,
                    hash: None,
                    error: None,
                }),
                Err(error) => {
                    failed += 1;
                    dir_results.push(TargetResult {
                        target_id: target.target_id,
                        dest_path: target.dest_path.clone(),
                        status: EntryStatus::Error,
                        hash: None,
                        error: Some(error.to_string()),
                    });
                }
            }
        }
        let dir_ok = dir_results
            .iter()
            .all(|result| result.status == EntryStatus::Copied);
        let dir_status = if dir_ok {
            EntryStatus::Copied
        } else if dir_results
            .iter()
            .any(|result| result.status == EntryStatus::Copied)
        {
            EntryStatus::Partial
        } else {
            EntryStatus::Error
        };
        let dir_error = dir_results.iter().find_map(|result| result.error.clone());
        let mut snapshot = updated_snapshot(entry, dir_status, None, None, dir_error);
        snapshot.targets = dir_results
            .iter()
            .map(|result| TargetSnapshot {
                target_id: result.target_id,
                dest_path: result.dest_path.clone(),
                status: result.status,
                target_hash: None,
                error_message: result.error.clone(),
            })
            .collect();
        let _ = tx.send(Internal::EntryUpdated {
            task_id,
            entry: snapshot,
        });
    }

    let bytes_done = Arc::new(AtomicU64::new(0));
    let files_done = Arc::new(AtomicU32::new(0));
    let files_skipped = Arc::new(AtomicU32::new(0));
    let files_failed = Arc::new(AtomicU32::new(failed));
    let bytes_total = task.totals.bytes;
    let started = Instant::now();

    let (queue_tx, queue_rx) = unbounded::<StoredEntry>();
    let mut file_count = 0usize;
    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::File) {
        if matches!(
            entry.status,
            EntryStatus::Copied | EntryStatus::Verified | EntryStatus::Moved | EntryStatus::Deleted
        ) {
            files_done.fetch_add(1, Ordering::Relaxed);
            bytes_done.fetch_add(entry.size, Ordering::Relaxed);
            continue;
        }
        if entry.error_message.is_some() || entry.status == EntryStatus::ScanError {
            files_failed.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if queue_tx.send(entry.clone()).is_ok() {
            file_count += 1;
        }
    }
    drop(queue_tx);

    let worker_count = task.options.threads.max(1).min(file_count.max(1));
    let slots: Vec<Arc<WorkerSlot>> = (0..worker_count)
        .map(|_| Arc::new(WorkerSlot::new()))
        .collect();
    let stop_report = Arc::new(AtomicBool::new(false));
    let reporter = {
        let tx = tx.clone();
        let stop = stop_report.clone();
        let bytes = bytes_done.clone();
        let done_count = files_done.clone();
        let skipped_count = files_skipped.clone();
        let failed_count = files_failed.clone();
        let slots = slots.clone();
        thread::spawn(move || {
            let mut last_bytes = 0u64;
            let mut last_at = Instant::now();
            let mut previous: Vec<(i64, u64, Instant, f64)> =
                vec![(-1, 0, Instant::now(), 0.0); slots.len()];
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100));
                let now = Instant::now();
                let done = bytes.load(Ordering::Relaxed);
                let elapsed = now.duration_since(last_at).as_secs_f64();
                let speed = if elapsed > 0.0 {
                    done.saturating_sub(last_bytes) as f64 / elapsed
                } else {
                    0.0
                };
                last_bytes = done;
                last_at = now;
                let remaining = bytes_total.saturating_sub(done);
                let eta = if speed > 1.0 {
                    Some((remaining as f64 / speed).round() as u64)
                } else {
                    None
                };
                let mut workers = Vec::with_capacity(slots.len());
                for (index, slot) in slots.iter().enumerate() {
                    let entry = slot.entry.load(Ordering::Relaxed);
                    let bytes = slot.bytes_done.load(Ordering::Relaxed);
                    let total = slot.bytes_total.load(Ordering::Relaxed);
                    let (previous_entry, previous_bytes, previous_at, previous_speed) =
                        previous[index];
                    let worker_speed = if entry < 0 || total == 0 {
                        0.0
                    } else {
                        let elapsed = now.duration_since(previous_at).as_secs_f64();
                        let delta = if entry == previous_entry {
                            bytes.saturating_sub(previous_bytes)
                        } else {
                            bytes
                        };
                        let instant = if elapsed > 0.0 {
                            delta as f64 / elapsed
                        } else {
                            0.0
                        };
                        if instant > 0.0 {
                            if entry == previous_entry && previous_speed > 0.0 {
                                0.7 * previous_speed + 0.3 * instant
                            } else {
                                instant
                            }
                        } else if entry == previous_entry {
                            previous_speed * 0.5
                        } else {
                            0.0
                        }
                    };
                    previous[index] = (entry, bytes, now, worker_speed);
                    workers.push(WorkerProgress {
                        worker: index,
                        entry_id: (entry >= 0).then_some(entry),
                        bytes_done: if entry >= 0 { bytes } else { 0 },
                        bytes_total: if entry >= 0 { total } else { 0 },
                        speed_bps: worker_speed,
                    });
                }
                let _ = tx.send(Internal::Progress {
                    task_id,
                    bytes_done: done,
                    bytes_total,
                    files_done: done_count.load(Ordering::Relaxed),
                    files_skipped: skipped_count.load(Ordering::Relaxed),
                    files_failed: failed_count.load(Ordering::Relaxed),
                    speed_bps: speed,
                    eta_secs: eta,
                    workers,
                });
            }
        })
    };

    let mut workers = Vec::with_capacity(worker_count);
    for slot in &slots {
        let receiver = queue_rx.clone();
        let slot = Arc::clone(slot);
        let options = task.options.clone();
        let worker_control = control.clone();
        let worker_skip = skip_target.clone();
        let worker_current = current_entry.clone();
        let worker_bytes = bytes_done.clone();
        let worker_done = files_done.clone();
        let worker_skipped = files_skipped.clone();
        let worker_failed = files_failed.clone();
        let worker_tx = tx.clone();
        let worker_policy = conflict_policy.clone();
        let default_target_root = task.targets.first().cloned();
        let worker_conflict_lock = conflict_lock.clone();
        workers.push(thread::spawn(move || {
            while let Ok(entry) = receiver.recv() {
                if worker_control.cancel.is_cancelled() {
                    break;
                }
                let targets: Vec<_> = entry.targets.clone();
                if targets.is_empty() {
                    worker_failed.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                worker_current.store(entry.id, Ordering::Relaxed);
                slot.entry.store(entry.id, Ordering::Relaxed);
                slot.bytes_done.store(0, Ordering::Relaxed);
                slot.bytes_total.store(
                    entry.size.saturating_mul(targets.len() as u64),
                    Ordering::Relaxed,
                );
                let _ = worker_tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(&entry, EntryStatus::Writing, None, None, None),
                });
                let source_meta = FileMeta {
                    size: entry.size,
                    modified_ms: entry.mtime_ms,
                };
                let mut source_hash: Option<String> = None;
                let _ = &mut source_hash;
                let mut target_results: Vec<TargetResult> = Vec::new();
                let mut cancelled_here = false;
                for (target_index, target) in targets.iter().enumerate() {
                    let target_root = entry
                        .target_roots
                        .get(target_index)
                        .cloned()
                        .or_else(|| default_target_root.clone())
                        .unwrap_or_default();
                    if let Some(parent) = target.dest_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let mut destination = target.dest_path.clone();
                    let mut mode = DestinationMode::Replace;
                    if destination.exists() {
                        let target_meta = fs::metadata(&destination)
                            .map(|metadata| file_meta(&metadata))
                            .unwrap_or(FileMeta {
                                size: 0,
                                modified_ms: None,
                            });
                        let mut policy = *worker_policy.lock().unwrap();
                        let _conflict_guard = if policy == ConflictPolicy::Ask {
                            Some(worker_conflict_lock.lock().unwrap())
                        } else {
                            None
                        };
                        if _conflict_guard.is_some() {
                            policy = *worker_policy.lock().unwrap();
                        }
                        if policy == ConflictPolicy::Ask {
                            let (reply_tx, reply_rx) = bounded(1);
                            let _ = worker_tx.send(Internal::ConflictRequested {
                                task_id,
                                entry_id: entry.id,
                                incoming: ConflictFile {
                                    path: entry.source_path.clone(),
                                    size: source_meta.size,
                                    modified_ms: source_meta.modified_ms,
                                },
                                existing: ConflictFile {
                                    path: destination.clone(),
                                    size: target_meta.size,
                                    modified_ms: target_meta.modified_ms,
                                },
                                reply: reply_tx,
                            });
                            loop {
                                match reply_rx.recv_timeout(Duration::from_millis(100)) {
                                    Ok(decision) => {
                                        policy = if decision == ConflictPolicy::Ask {
                                            ConflictPolicy::Skip
                                        } else {
                                            decision
                                        };
                                        break;
                                    }
                                    Err(RecvTimeoutError::Timeout) => {
                                        if worker_control.cancel.is_cancelled() {
                                            policy = ConflictPolicy::Skip;
                                            break;
                                        }
                                    }
                                    Err(RecvTimeoutError::Disconnected) => {
                                        policy = ConflictPolicy::Skip;
                                        break;
                                    }
                                }
                            }
                        }
                        match decide(policy, source_meta, target_meta) {
                            ConflictDecision::Write => {}
                            ConflictDecision::Skip | ConflictDecision::Ask => {
                                target_results.push(TargetResult {
                                    target_id: target.target_id,
                                    dest_path: destination,
                                    status: EntryStatus::Skipped,
                                    hash: None,
                                    error: None,
                                });
                                continue;
                            }
                            ConflictDecision::RenameIncoming => {
                                destination = free_name(&destination);
                                mode = DestinationMode::NoReplace;
                                let _ = worker_tx.send(Internal::EntryDestRenamed {
                                    task_id,
                                    entry_id: entry.id,
                                    target_id: target.target_id,
                                    dest_path: destination.clone(),
                                });
                            }
                            ConflictDecision::RenameTargetThenWrite => {
                                let renamed = free_name(&destination);
                                if fs::rename(&destination, &renamed).is_err() {
                                    target_results.push(TargetResult {
                                        target_id: target.target_id,
                                        dest_path: destination,
                                        status: EntryStatus::Error,
                                        hash: None,
                                        error: Some(
                                            "could not rename the existing target".to_string(),
                                        ),
                                    });
                                    continue;
                                }
                            }
                        }
                    }
                    let target_base = entry.size.saturating_mul(target_index as u64);
                    let progress_slot = slot.clone();
                    let result = copy_file_with_mode(
                        &entry.source_path,
                        &destination,
                        &target_root,
                        &options,
                        &worker_control,
                        &|| worker_skip.load(Ordering::Relaxed) == entry.id,
                        mode,
                        |bytes| {
                            progress_slot
                                .bytes_done
                                .store(target_base.saturating_add(bytes), Ordering::Relaxed);
                        },
                    );
                    match result {
                        Ok(outcome) => {
                            source_hash = Some(outcome.source_hash.clone());
                            let mut status = EntryStatus::Copied;
                            let mut target_hash = None;
                            let mut error = None;
                            if options.verify_after_copy {
                                match verify_file(
                                    &destination,
                                    &outcome.source_hash,
                                    options.algorithm,
                                    &worker_control.cancel,
                                ) {
                                    Ok(true) => {
                                        status = EntryStatus::Verified;
                                        target_hash = Some(outcome.source_hash.clone());
                                    }
                                    Ok(false) => {
                                        status = EntryStatus::Mismatch;
                                        target_hash = hash_file(
                                            &destination,
                                            options.algorithm,
                                            &worker_control.cancel,
                                            |_| {},
                                        )
                                        .ok();
                                        error = Some("hash mismatch".to_string());
                                    }
                                    Err(verify_error) => {
                                        status = EntryStatus::Error;
                                        error = Some(verify_error.to_string());
                                    }
                                }
                            }
                            target_results.push(TargetResult {
                                target_id: target.target_id,
                                dest_path: destination,
                                status,
                                hash: target_hash.or(Some(outcome.source_hash.clone())),
                                error,
                            });
                        }
                        Err(CopyError::Cancelled) => {
                            cancelled_here = true;
                            break;
                        }
                        Err(CopyError::Skipped) => {
                            target_results.push(TargetResult {
                                target_id: target.target_id,
                                dest_path: destination,
                                status: EntryStatus::Skipped,
                                hash: None,
                                error: None,
                            });
                        }
                        Err(error) => {
                            target_results.push(TargetResult {
                                target_id: target.target_id,
                                dest_path: destination,
                                status: EntryStatus::Error,
                                hash: None,
                                error: Some(error.to_string()),
                            });
                        }
                    }
                }
                worker_current.store(-1, Ordering::Relaxed);
                slot.reset();
                if cancelled_here {
                    let _ = worker_tx.send(Internal::EntryUpdated {
                        task_id,
                        entry: updated_snapshot(&entry, EntryStatus::Pending, None, None, None),
                    });
                    break;
                }
                let good = target_results
                    .iter()
                    .filter(|result| {
                        matches!(result.status, EntryStatus::Copied | EntryStatus::Verified)
                    })
                    .count();
                let bad = target_results
                    .iter()
                    .filter(|result| {
                        matches!(result.status, EntryStatus::Error | EntryStatus::Mismatch)
                    })
                    .count();
                let skipped = target_results
                    .iter()
                    .filter(|result| result.status == EntryStatus::Skipped)
                    .count();
                let status = if good == 0 && bad == 0 {
                    EntryStatus::Skipped
                } else if bad == 0 && skipped > 0 {
                    EntryStatus::Partial
                } else if bad == 0 {
                    if target_results
                        .iter()
                        .all(|result| result.status == EntryStatus::Verified)
                    {
                        EntryStatus::Verified
                    } else {
                        EntryStatus::Copied
                    }
                } else if good > 0 {
                    EntryStatus::Partial
                } else {
                    EntryStatus::Error
                };
                if status == EntryStatus::Partial || status == EntryStatus::Error {
                    worker_failed.fetch_add(1, Ordering::Relaxed);
                } else if status == EntryStatus::Skipped {
                    worker_skipped.fetch_add(1, Ordering::Relaxed);
                } else {
                    worker_done.fetch_add(1, Ordering::Relaxed);
                    if let Some(hash) = &source_hash {
                        let _ = hash;
                    }
                }
                let all_targets_ok = !target_results.is_empty()
                    && target_results.iter().all(|result| {
                        matches!(result.status, EntryStatus::Copied | EntryStatus::Verified)
                    });
                let first_error = target_results
                    .iter()
                    .find_map(|result| result.error.clone());
                let snapshot = EntrySnapshot {
                    id: entry.id,
                    relative_path: entry.relative_path.clone(),
                    kind: entry.kind,
                    size: entry.size,
                    status,
                    source_hash: source_hash.clone(),
                    target_hash: target_results.iter().find_map(|result| result.hash.clone()),
                    error_message: first_error,
                    targets: target_results
                        .iter()
                        .map(|result| TargetSnapshot {
                            target_id: result.target_id,
                            dest_path: result.dest_path.clone(),
                            status: result.status,
                            target_hash: result.hash.clone(),
                            error_message: result.error.clone(),
                        })
                        .collect(),
                };
                let _ = worker_tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: snapshot,
                });
                if status == EntryStatus::Verified || status == EntryStatus::Copied {
                    let _ = worker_bytes.fetch_add(entry.size, Ordering::Relaxed);
                }
                if task.kind == TaskKind::Move && all_targets_ok {
                    let _ = fs::remove_file(&entry.source_path);
                }
                let _ = worker_skip.compare_exchange(
                    entry.id,
                    -1,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
        }));
    }
    drop(queue_rx);

    for worker in workers {
        let _ = worker.join();
    }
    stop_report.store(true, Ordering::Relaxed);
    let _ = reporter.join();

    let cancelled = control.cancel.is_cancelled();
    let done = bytes_done.load(Ordering::Relaxed);
    let elapsed = started.elapsed().as_secs_f64();
    let speed = if elapsed > 0.0 {
        done as f64 / elapsed
    } else {
        0.0
    };
    let remaining = bytes_total.saturating_sub(done);
    let eta = if speed > 1.0 {
        Some((remaining as f64 / speed).round() as u64)
    } else {
        Some(0)
    };
    let _ = tx.send(Internal::Progress {
        task_id,
        bytes_done: done,
        bytes_total,
        files_done: files_done.load(Ordering::Relaxed),
        files_skipped: files_skipped.load(Ordering::Relaxed),
        files_failed: files_failed.load(Ordering::Relaxed),
        speed_bps: speed,
        eta_secs: eta,
        workers: slots
            .iter()
            .enumerate()
            .map(|(index, _)| WorkerProgress {
                worker: index,
                ..WorkerProgress::default()
            })
            .collect(),
    });

    let outcome = if cancelled {
        TaskOutcome::Cancelled
    } else if files_failed.load(Ordering::Relaxed) > 0 {
        TaskOutcome::CompletedWithErrors
    } else {
        TaskOutcome::Success
    };
    let _ = tx.send(Internal::Finished {
        task_id,
        outcome,
        error: None,
    });
}
