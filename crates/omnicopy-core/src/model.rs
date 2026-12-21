use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type TaskId = i64;
pub type EntryId = i64;
pub type TargetId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    Copy,
    Move,
    Test,
    Verify,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Scanning,
    Running,
    Paused,
    Stopping,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

impl TaskState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Scanning => "scanning",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Stopping => "stopping",
            Self::Verifying => "verifying",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "scanning" => Self::Scanning,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "stopping" => Self::Stopping,
            "verifying" => Self::Verifying,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Queued,
        }
    }
}

impl EntryStatus {
    pub fn needs_work(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Reading | Self::Writing | Self::Copied | Self::Tested
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Reading => "reading",
            Self::Writing => "writing",
            Self::Copied => "copied",
            Self::Tested => "tested",
            Self::Verified => "verified",
            Self::Moved => "moved",
            Self::Skipped => "skipped",
            Self::Error => "error",
            Self::ScanError => "scan_error",
            Self::Deleted => "deleted",
            Self::Mismatch => "mismatch",
            Self::Partial => "partial",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "reading" => Self::Reading,
            "writing" => Self::Writing,
            "copied" => Self::Copied,
            "tested" => Self::Tested,
            "verified" => Self::Verified,
            "moved" => Self::Moved,
            "skipped" => Self::Skipped,
            "error" => Self::Error,
            "scan_error" => Self::ScanError,
            "deleted" => Self::Deleted,
            "mismatch" => Self::Mismatch,
            "partial" => Self::Partial,
            _ => Self::Pending,
        }
    }
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Dir => "dir",
            Self::Symlink => "symlink",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "dir" => Self::Dir,
            "symlink" => Self::Symlink,
            _ => Self::File,
        }
    }
}

impl TaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Test => "test",
            Self::Verify => "verify",
            Self::Delete => "delete",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "move" => Self::Move,
            "test" => Self::Test,
            "verify" => Self::Verify,
            "delete" => Self::Delete,
            _ => Self::Copy,
        }
    }
}

impl PathMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppendName => "append_name",
            Self::AppendSourcePath => "append_source_path",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "append_source_path" => Self::AppendSourcePath,
            _ => Self::AppendName,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryStatus {
    Pending,
    Reading,
    Writing,
    Copied,
    Tested,
    Verified,
    Moved,
    Skipped,
    Error,
    ScanError,
    Deleted,
    Mismatch,
    Partial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashAlgorithm {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Blake3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathMode {
    AppendName,
    AppendSourcePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    Ask,
    Overwrite,
    Skip,
    KeepBoth,
    OverwriteOlder,
    OverwriteSmaller,
    OverwriteDifferentSize,
    RenameIncoming,
    RenameTarget,
    RenameTargetOlder,
    RenameTargetDifferentTime,
}

impl ConflictPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Overwrite => "overwrite",
            Self::Skip => "skip",
            Self::KeepBoth => "keep_both",
            Self::OverwriteOlder => "overwrite_older",
            Self::OverwriteSmaller => "overwrite_smaller",
            Self::OverwriteDifferentSize => "overwrite_different_size",
            Self::RenameIncoming => "rename_incoming",
            Self::RenameTarget => "rename_target",
            Self::RenameTargetOlder => "rename_target_older",
            Self::RenameTargetDifferentTime => "rename_target_different_time",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyOptions {
    pub chunk_bytes: usize,
    pub buffers_per_worker: usize,
    pub threads: usize,
    pub verify_after_copy: bool,
    pub algorithm: HashAlgorithm,
    pub overwrite: bool,
    #[serde(default = "default_overwrite_policy")]
    pub collision_policy: ConflictPolicy,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            chunk_bytes: 1 << 20,
            buffers_per_worker: 2,
            threads: 4,
            verify_after_copy: true,
            algorithm: HashAlgorithm::Sha256,
            overwrite: true,
            collision_policy: ConflictPolicy::Overwrite,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewTask {
    pub kind: TaskKind,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<PathBuf>,
    pub options: CopyOptions,
    pub path_mode: PathMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntryDraft {
    pub source_root: PathBuf,
    pub source_path: PathBuf,
    pub relative_path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub mtime_ms: Option<i64>,
    pub attributes: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnFinish {
    #[default]
    KeepOpen,
    CloseApp,
    Shutdown,
    Sleep,
    Hibernate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    pub verify_after_copy: bool,
    pub threads: usize,
    pub algorithm: HashAlgorithm,
    pub history_days: u32,
    #[serde(default = "default_ask_policy")]
    pub collision_policy: ConflictPolicy,
    #[serde(default)]
    pub on_finish: OnFinish,
    #[serde(default)]
    pub ui_theme: UiTheme,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            verify_after_copy: true,
            threads: 4,
            algorithm: HashAlgorithm::Sha256,
            history_days: 7,
            collision_policy: ConflictPolicy::Ask,
            on_finish: OnFinish::KeepOpen,
            ui_theme: UiTheme::System,
        }
    }
}

impl HashAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Crc32 => "crc32",
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Blake3 => "blake3",
        }
    }
}

fn default_overwrite_policy() -> ConflictPolicy {
    ConflictPolicy::Overwrite
}

fn default_ask_policy() -> ConflictPolicy {
    ConflictPolicy::Ask
}

impl Preferences {
    pub fn copy_options(&self) -> CopyOptions {
        CopyOptions {
            verify_after_copy: self.verify_after_copy,
            threads: self.threads,
            algorithm: self.algorithm,
            collision_policy: self.collision_policy,
            ..CopyOptions::default()
        }
    }
}
