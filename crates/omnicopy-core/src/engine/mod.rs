pub mod event;

pub use event::{EngineEvent, EntrySnapshot, TaskOutcome};

use crate::copy::{CopyControl, CopyError, copy_file};
use crate::hash::{hash_file, verify_file};
use crate::model::{EntryKind, EntryStatus, NewTask, TaskId, TaskState};
use crate::platform::PlatformOps;
use crate::scan::{ScanError, Scanned, scan_task};
use crate::store::{Store, StoreError, StoredEntry, TargetRecord};
use crossbeam_channel::{Receiver, Sender, select, unbounded};
use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("engine stopped")]
    Stopped,
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

enum Command {
    CreateTask(NewTask),
    Start(TaskId),
    CancelScan(TaskId),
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
    Progress {
        task_id: TaskId,
        bytes_done: u64,
        bytes_total: u64,
        files_done: u32,
        files_skipped: u32,
        files_failed: u32,
    },
    Finished {
        task_id: TaskId,
        outcome: TaskOutcome,
        error: Option<String>,
    },
}

struct TaskControl {
    control: CopyControl,
    targets: Vec<TargetRecord>,
    start_requested: bool,
}

pub struct EngineHandle {
    commands: Sender<Command>,
    events: Receiver<EngineEvent>,
    join: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn create_task(&self, task: NewTask) -> Result<(), EngineError> {
        self.commands
            .send(Command::CreateTask(task))
            .map_err(|_| EngineError::Stopped)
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

    pub fn next_event(&self, timeout: Duration) -> Option<EngineEvent> {
        self.events.recv_timeout(timeout).ok()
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
                active: None,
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
    active: Option<TaskId>,
}

impl Engine {
    fn run(&mut self) {
        loop {
            select! {
                recv(self.commands) -> message => match message {
                    Ok(Command::Shutdown) => {
                        for control in self.tasks.values() {
                            control.control.cancel.cancel();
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
            Command::CreateTask(task) => self.create_task(task),
            Command::Start(id) => self.start_task(id),
            Command::CancelScan(id) => {
                if let Some(control) = self.tasks.get(&id) {
                    control.control.cancel.cancel();
                }
            }
            Command::Shutdown => {}
        }
    }

    fn create_task(&mut self, task: NewTask) {
        if task.targets.is_empty() {
            tracing::error!("a task needs at least one target");
            return;
        }
        let created = match self.store.create_task(&task) {
            Ok(created) => created,
            Err(error) => {
                tracing::error!("could not create task: {error}");
                return;
            }
        };
        if let Err(error) = self.store.set_task_state(created.id, TaskState::Scanning) {
            tracing::error!("could not mark task scanning: {error}");
        }
        self.tasks.insert(
            created.id,
            TaskControl {
                control: CopyControl::default(),
                targets: created.targets,
                start_requested: false,
            },
        );
        self.emit(EngineEvent::TaskCreated {
            task_id: created.id,
            state: TaskState::Scanning,
        });
        self.emit(EngineEvent::TaskStateChanged {
            task_id: created.id,
            state: TaskState::Scanning,
        });
        self.spawn_scan(created.id, task);
    }

    fn spawn_scan(&mut self, task_id: TaskId, task: NewTask) {
        let target = task.targets[0].clone();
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
            Ok(TaskState::Scanning) => {
                if let Some(control) = self.tasks.get_mut(&task_id) {
                    control.start_requested = true;
                }
            }
            Ok(TaskState::Queued) => self.run_task(task_id),
            _ => {}
        }
    }

    fn run_task(&mut self, task_id: TaskId) {
        if self.active.is_some() {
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
        thread::spawn(move || run_entries(task_id, task, entries, copy_control, tx));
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
            Internal::EntryUpdated {
                task_id,
                entry: snapshot,
            } => {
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
                    let _ = self.store.set_target_state(
                        snapshot.id,
                        target_id,
                        snapshot.status,
                        snapshot.target_hash.as_deref(),
                        snapshot.error_message.as_deref(),
                    );
                }
                self.emit(EngineEvent::EntryUpdated {
                    task_id,
                    entry: snapshot,
                });
            }
            Internal::Progress {
                task_id,
                bytes_done,
                bytes_total,
                files_done,
                files_skipped,
                files_failed,
            } => {
                self.emit(EngineEvent::Progress {
                    task_id,
                    bytes_done,
                    bytes_total,
                    files_done,
                    files_skipped,
                    files_failed,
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
                    self.finish_task(task_id, TaskOutcome::Failed, Some(error.to_string()));
                    return;
                }
                let _ = self.store.set_task_totals(task_id, totals);
                let _ = self.store.set_task_state(task_id, TaskState::Queued);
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
                self.emit(EngineEvent::TaskStateChanged {
                    task_id,
                    state: TaskState::Queued,
                });
                let start = self
                    .tasks
                    .get(&task_id)
                    .map(|control| control.start_requested)
                    .unwrap_or(false);
                if start {
                    self.run_task(task_id);
                }
            }
            Err(ScanError::Cancelled) => {
                self.finish_task(task_id, TaskOutcome::Cancelled, None);
            }
            Err(error) => {
                self.finish_task(task_id, TaskOutcome::Failed, Some(error.to_string()));
            }
        }
    }

    fn finish_task(&mut self, task_id: TaskId, outcome: TaskOutcome, error: Option<String>) {
        let state = match outcome {
            TaskOutcome::Success | TaskOutcome::CompletedWithErrors => TaskState::Done,
            TaskOutcome::Cancelled => TaskState::Cancelled,
            TaskOutcome::Failed => TaskState::Failed,
        };
        let _ = self.store.set_task_state(task_id, state);
        self.tasks.remove(&task_id);
        if self.active == Some(task_id) {
            self.active = None;
        }
        if let Some(error) = error {
            self.emit(EngineEvent::LogLine {
                task_id,
                line: error,
            });
        }
        self.emit(EngineEvent::TaskStateChanged { task_id, state });
        self.emit(EngineEvent::TaskFinished { task_id, outcome });
    }

    fn emit(&self, event: EngineEvent) {
        let _ = self.events.send(event);
    }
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
    }
}

fn run_entries(
    task_id: TaskId,
    task: crate::store::TaskRecord,
    entries: Vec<StoredEntry>,
    control: CopyControl,
    tx: Sender<Internal>,
) {
    let mut bytes_done = 0u64;
    let mut files_done = 0u32;
    let mut files_skipped = 0u32;
    let mut files_failed = 0u32;

    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::Dir) {
        if entry.error_message.is_some() || entry.status == EntryStatus::ScanError {
            files_failed += 1;
            continue;
        }
        let Some(destination) = entry.targets.first().map(|target| target.dest_path.clone()) else {
            files_failed += 1;
            continue;
        };
        match fs::create_dir_all(&destination) {
            Ok(()) => {
                let _ = tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(entry, EntryStatus::Copied, None, None, None),
                });
            }
            Err(error) => {
                files_failed += 1;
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

    for entry in entries.iter().filter(|entry| entry.kind == EntryKind::File) {
        if entry.error_message.is_some() || entry.status == EntryStatus::ScanError {
            files_failed += 1;
            continue;
        }
        let Some(destination) = entry.targets.first().map(|target| target.dest_path.clone()) else {
            files_failed += 1;
            continue;
        };
        let _ = tx.send(Internal::EntryUpdated {
            task_id,
            entry: updated_snapshot(entry, EntryStatus::Writing, None, None, None),
        });

        let outcome = copy_file(
            &entry.source_path,
            &destination,
            &task.options,
            &control,
            &|| false,
            |_| {},
        );

        match outcome {
            Ok(outcome) => {
                let mut target_hash = None;
                let mut status = EntryStatus::Copied;
                if task.options.verify_after_copy {
                    match verify_file(
                        &destination,
                        &outcome.source_hash,
                        task.options.algorithm,
                        &control.cancel,
                    ) {
                        Ok(true) => {
                            status = EntryStatus::Verified;
                            target_hash = Some(outcome.source_hash.clone());
                        }
                        Ok(false) => {
                            status = EntryStatus::Mismatch;
                            target_hash = hash_file(
                                &destination,
                                task.options.algorithm,
                                &control.cancel,
                                |_| {},
                            )
                            .ok();
                        }
                        Err(error) => {
                            status = EntryStatus::Error;
                            let _ = tx.send(Internal::EntryUpdated {
                                task_id,
                                entry: updated_snapshot(
                                    entry,
                                    status,
                                    Some(outcome.source_hash.clone()),
                                    None,
                                    Some(error.to_string()),
                                ),
                            });
                            files_failed += 1;
                            continue;
                        }
                    }
                }
                bytes_done += outcome.bytes;
                if matches!(status, EntryStatus::Copied | EntryStatus::Verified) {
                    files_done += 1;
                } else {
                    files_failed += 1;
                }
                let _ = tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(
                        entry,
                        status,
                        Some(outcome.source_hash),
                        target_hash,
                        None,
                    ),
                });
            }
            Err(CopyError::Cancelled) => {
                let _ = tx.send(Internal::Finished {
                    task_id,
                    outcome: TaskOutcome::Cancelled,
                    error: None,
                });
                return;
            }
            Err(CopyError::Skipped) => {
                files_skipped += 1;
                let _ = tx.send(Internal::EntryUpdated {
                    task_id,
                    entry: updated_snapshot(entry, EntryStatus::Skipped, None, None, None),
                });
            }
            Err(error) => {
                files_failed += 1;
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

        let _ = tx.send(Internal::Progress {
            task_id,
            bytes_done,
            bytes_total: task.totals.bytes,
            files_done,
            files_skipped,
            files_failed,
        });
    }

    let outcome = if files_failed > 0 {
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
