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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyOptions {
    pub chunk_bytes: usize,
    pub buffers_per_worker: usize,
    pub threads: usize,
    pub verify_after_copy: bool,
    pub algorithm: HashAlgorithm,
    pub overwrite: bool,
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
