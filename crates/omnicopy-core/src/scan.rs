use crate::cancel::CancelToken;
use crate::model::{EntryDraft, EntryKind, PathMode, Totals};
use crate::paths::destination;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("cancelled")]
    Cancelled,
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid path: {0}")]
    Path(String),
}

pub struct Scanned {
    pub entries: Vec<EntryDraft>,
    pub totals: Totals,
    pub issues: usize,
}

pub fn scan_task(
    roots: &[PathBuf],
    target: &Path,
    mode: PathMode,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(Totals),
) -> Result<Scanned, ScanError> {
    let mut entries = Vec::new();
    let mut totals = Totals::default();
    let mut issues = 0usize;
    let mut used = HashSet::new();

    for root in roots {
        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }
        let base = unique(base_path(root, mode), &mut used);
        let root_meta = fs::symlink_metadata(root).map_err(|source| ScanError::Io {
            path: root.clone(),
            source,
        })?;

        if root_meta.file_type().is_symlink() {
            let meta = match fs::metadata(root) {
                Ok(meta) => meta,
                Err(error) => {
                    issues += 1;
                    entries.push(EntryDraft {
                        source_root: root.clone(),
                        source_path: root.clone(),
                        relative_path: base.clone(),
                        kind: EntryKind::Symlink,
                        size: 0,
                        mtime_ms: None,
                        attributes: None,
                        error: Some(error.to_string()),
                    });
                    continue;
                }
            };
            if meta.is_dir() {
                issues += 1;
                let relative = base.clone();
                destination(target, &relative)
                    .map_err(|error| ScanError::Path(error.to_string()))?;
                entries.push(EntryDraft {
                    source_root: root.clone(),
                    source_path: root.clone(),
                    relative_path: relative,
                    kind: EntryKind::Symlink,
                    size: 0,
                    mtime_ms: mtime_ms(&meta),
                    attributes: None,
                    error: Some("directory symlink skipped".to_string()),
                });
                continue;
            }
        }

        for item in WalkDir::new(root).follow_links(false) {
            if cancel.is_cancelled() {
                return Err(ScanError::Cancelled);
            }
            match item {
                Ok(entry) => {
                    let path = entry.path();
                    let inside = path.strip_prefix(root).unwrap_or(Path::new(""));
                    let relative = if entry.depth() == 0 {
                        base.clone()
                    } else {
                        unique(base.join(inside), &mut used)
                    };
                    destination(target, &relative)
                        .map_err(|error| ScanError::Path(error.to_string()))?;

                    let symlink_meta = match fs::symlink_metadata(path) {
                        Ok(meta) => meta,
                        Err(error) => {
                            issues += 1;
                            entries.push(EntryDraft {
                                source_root: root.clone(),
                                source_path: path.to_path_buf(),
                                relative_path: relative,
                                kind: EntryKind::File,
                                size: 0,
                                mtime_ms: None,
                                attributes: None,
                                error: Some(error.to_string()),
                            });
                            continue;
                        }
                    };

                    if symlink_meta.file_type().is_symlink() {
                        let meta = match fs::metadata(path) {
                            Ok(meta) => meta,
                            Err(error) => {
                                issues += 1;
                                entries.push(EntryDraft {
                                    source_root: root.clone(),
                                    source_path: path.to_path_buf(),
                                    relative_path: relative,
                                    kind: EntryKind::Symlink,
                                    size: 0,
                                    mtime_ms: None,
                                    attributes: None,
                                    error: Some(error.to_string()),
                                });
                                continue;
                            }
                        };
                        if meta.is_dir() {
                            issues += 1;
                            entries.push(EntryDraft {
                                source_root: root.clone(),
                                source_path: path.to_path_buf(),
                                relative_path: relative,
                                kind: EntryKind::Symlink,
                                size: 0,
                                mtime_ms: mtime_ms(&meta),
                                attributes: None,
                                error: Some("directory symlink skipped".to_string()),
                            });
                        } else {
                            totals.files += 1;
                            totals.bytes += meta.len();
                            entries.push(EntryDraft {
                                source_root: root.clone(),
                                source_path: path.to_path_buf(),
                                relative_path: relative,
                                kind: EntryKind::File,
                                size: meta.len(),
                                mtime_ms: mtime_ms(&meta),
                                attributes: None,
                                error: None,
                            });
                        }
                    } else if entry.file_type().is_dir() {
                        totals.folders += 1;
                        entries.push(EntryDraft {
                            source_root: root.clone(),
                            source_path: path.to_path_buf(),
                            relative_path: relative,
                            kind: EntryKind::Dir,
                            size: 0,
                            mtime_ms: mtime_ms(&symlink_meta),
                            attributes: None,
                            error: None,
                        });
                    } else {
                        totals.files += 1;
                        totals.bytes += symlink_meta.len();
                        entries.push(EntryDraft {
                            source_root: root.clone(),
                            source_path: path.to_path_buf(),
                            relative_path: relative,
                            kind: EntryKind::File,
                            size: symlink_meta.len(),
                            mtime_ms: mtime_ms(&symlink_meta),
                            attributes: None,
                            error: None,
                        });
                    }

                    if entries.len().is_multiple_of(500) {
                        on_progress(totals);
                    }
                }
                Err(error) => {
                    issues += 1;
                    let path = error
                        .path()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| root.clone());
                    let inside = path.strip_prefix(root).unwrap_or(Path::new(""));
                    let relative = if inside.as_os_str().is_empty() {
                        base.clone()
                    } else {
                        unique(base.join(inside), &mut used)
                    };
                    destination(target, &relative)
                        .map_err(|path_error| ScanError::Path(path_error.to_string()))?;
                    entries.push(EntryDraft {
                        source_root: root.clone(),
                        source_path: path,
                        relative_path: relative,
                        kind: EntryKind::Dir,
                        size: 0,
                        mtime_ms: None,
                        attributes: None,
                        error: Some(error.to_string()),
                    });
                }
            }
        }
        on_progress(totals);
    }

    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(Scanned {
        entries,
        totals,
        issues,
    })
}

fn base_path(root: &Path, mode: PathMode) -> PathBuf {
    match mode {
        PathMode::AppendName => root
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("root")),
        PathMode::AppendSourcePath => {
            let mut out = PathBuf::new();
            for component in root.components() {
                if let Component::Normal(part) = component {
                    out.push(part);
                }
            }
            if out.as_os_str().is_empty() {
                PathBuf::from("root")
            } else {
                out
            }
        }
    }
}

fn unique(mut relative: PathBuf, used: &mut HashSet<PathBuf>) -> PathBuf {
    if used.insert(dedupe_key(&relative)) {
        return relative;
    }
    let parent = relative.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = relative
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let extension = relative
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let mut number = 2;
    loop {
        let candidate = parent.join(format!("{stem} ({number}){extension}"));
        if used.insert(dedupe_key(&candidate)) {
            relative = candidate;
            return relative;
        }
        number += 1;
    }
}

fn dedupe_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

fn mtime_ms(metadata: &fs::Metadata) -> Option<i64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
}
