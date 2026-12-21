use crate::model::{EntryId, EntryKind, EntryStatus, Preferences, TaskId, TaskState, Totals};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct TaskSummary {
    pub id: TaskId,
    pub state: TaskState,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub totals: Totals,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct ConflictFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    TaskList {
        tasks: Vec<TaskSummary>,
    },
    ConflictRequested {
        task_id: TaskId,
        entry_id: EntryId,
        incoming: ConflictFile,
        existing: ConflictFile,
    },
    TaskSelected {
        task_id: TaskId,
    },
    PreferencesChanged {
        preferences: Preferences,
    },
    QueueIdle {
        idle: bool,
    },
    Targets {
        favorites: Vec<PathBuf>,
        recents: Vec<PathBuf>,
    },
    TaskCreated {
        task_id: TaskId,
        state: TaskState,
    },
    TaskStateChanged {
        task_id: TaskId,
        state: TaskState,
    },
    ScanProgress {
        task_id: TaskId,
        files: u64,
        bytes: u64,
    },
    EntriesLoaded {
        task_id: TaskId,
        entries: Vec<EntrySnapshot>,
    },
    EntryUpdated {
        task_id: TaskId,
        entry: EntrySnapshot,
    },
    EntryDestRenamed {
        task_id: TaskId,
        entry_id: EntryId,
        dest_path: PathBuf,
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
    LogLine {
        task_id: TaskId,
        line: String,
    },
    TaskFinished {
        task_id: TaskId,
        outcome: TaskOutcome,
    },
}

#[derive(Debug, Clone, Default)]
pub struct WorkerProgress {
    pub worker: usize,
    pub entry_id: Option<EntryId>,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: f64,
}

#[derive(Debug, Clone)]
pub struct TargetSnapshot {
    pub target_id: crate::model::TargetId,
    pub dest_path: PathBuf,
    pub status: EntryStatus,
    pub target_hash: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EntrySnapshot {
    pub id: EntryId,
    pub relative_path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub status: EntryStatus,
    pub source_hash: Option<String>,
    pub target_hash: Option<String>,
    pub error_message: Option<String>,
    pub targets: Vec<TargetSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutcome {
    Success,
    CompletedWithErrors,
    Cancelled,
    Failed,
}
