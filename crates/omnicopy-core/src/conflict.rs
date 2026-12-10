use crate::model::ConflictPolicy;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileMeta {
    pub size: u64,
    pub modified_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictDecision {
    Ask,
    Write,
    Skip,
    RenameIncoming,
    RenameTargetThenWrite,
}

pub fn decide(policy: ConflictPolicy, source: FileMeta, target: FileMeta) -> ConflictDecision {
    let source_newer = source.modified_ms.unwrap_or(0) > target.modified_ms.unwrap_or(0);
    match policy {
        ConflictPolicy::Ask => ConflictDecision::Ask,
        ConflictPolicy::Overwrite => ConflictDecision::Write,
        ConflictPolicy::Skip => ConflictDecision::Skip,
        ConflictPolicy::KeepBoth | ConflictPolicy::RenameIncoming => {
            ConflictDecision::RenameIncoming
        }
        ConflictPolicy::OverwriteOlder => {
            if source_newer {
                ConflictDecision::Write
            } else {
                ConflictDecision::Skip
            }
        }
        ConflictPolicy::OverwriteSmaller => {
            if source.size > target.size {
                ConflictDecision::Write
            } else {
                ConflictDecision::Skip
            }
        }
        ConflictPolicy::OverwriteDifferentSize => {
            if source.size != target.size {
                ConflictDecision::Write
            } else {
                ConflictDecision::Skip
            }
        }
        ConflictPolicy::RenameTarget => ConflictDecision::RenameTargetThenWrite,
        ConflictPolicy::RenameTargetOlder => {
            if source_newer {
                ConflictDecision::RenameTargetThenWrite
            } else {
                ConflictDecision::Skip
            }
        }
        ConflictPolicy::RenameTargetDifferentTime => {
            if source.modified_ms.unwrap_or(0) != target.modified_ms.unwrap_or(0) {
                ConflictDecision::RenameTargetThenWrite
            } else {
                ConflictDecision::Skip
            }
        }
    }
}

pub fn free_name(path: &Path) -> PathBuf {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let extension = path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let mut number = 2;
    loop {
        let candidate = parent.join(format!("{stem} ({number}){extension}"));
        if !candidate.exists() {
            return candidate;
        }
        number += 1;
    }
}
