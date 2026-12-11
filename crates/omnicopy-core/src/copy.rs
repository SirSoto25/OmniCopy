use crate::cancel::CancelToken;
use crate::hash::StreamHasher;
use crate::model::CopyOptions;
use crate::paths::part_path;
use crate::pause::PauseGate;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DestinationMode {
    #[default]
    Replace,
    NoReplace,
}

#[derive(Debug, Clone, Default)]
pub struct CopyControl {
    pub cancel: CancelToken,
    pub pause: PauseGate,
}

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid path: {0}")]
    Path(String),
    #[error("cancelled")]
    Cancelled,
    #[error("skipped")]
    Skipped,
    #[error("destination already exists: {0}")]
    Exists(PathBuf),
    #[error("destination escapes the target root: {0}")]
    PathEscape(PathBuf),
}

pub struct CopyOutcome {
    pub bytes: u64,
    pub source_hash: String,
    pub elapsed: Duration,
}

pub fn copy_file(
    source: &Path,
    dest: &Path,
    target_root: &Path,
    options: &CopyOptions,
    control: &CopyControl,
    should_skip: &dyn Fn() -> bool,
    on_progress: impl FnMut(u64),
) -> Result<CopyOutcome, CopyError> {
    copy_file_with_mode(
        source,
        dest,
        target_root,
        options,
        control,
        should_skip,
        DestinationMode::Replace,
        on_progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn copy_file_with_mode(
    source: &Path,
    dest: &Path,
    target_root: &Path,
    options: &CopyOptions,
    control: &CopyControl,
    should_skip: &dyn Fn() -> bool,
    mode: DestinationMode,
    mut on_progress: impl FnMut(u64),
) -> Result<CopyOutcome, CopyError> {
    let started = Instant::now();
    let part = part_path(dest).map_err(|error| CopyError::Path(error.to_string()))?;
    fs::create_dir_all(target_root).map_err(|source| CopyError::Io {
        path: target_root.to_path_buf(),
        source,
    })?;
    let canonical_root = fs::canonicalize(target_root).map_err(|source| CopyError::Io {
        path: target_root.to_path_buf(),
        source,
    })?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|source| CopyError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        let canonical_parent = fs::canonicalize(parent).map_err(|source| CopyError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        if !canonical_parent.starts_with(&canonical_root) {
            return Err(CopyError::PathEscape(dest.to_path_buf()));
        }
    }
    if dest.exists() && !options.overwrite {
        return Err(CopyError::Exists(dest.to_path_buf()));
    }

    let mut source_file = File::open(source).map_err(|source_error| CopyError::Io {
        path: source.to_path_buf(),
        source: source_error,
    })?;
    let _ = fs::remove_file(&part);
    let mut part_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .map_err(|source_error| CopyError::Io {
            path: part.clone(),
            source: source_error,
        })?;
    let mut hasher = StreamHasher::new(options.algorithm);
    let mut buffer = vec![0u8; options.chunk_bytes.max(1)];
    let mut total = 0u64;

    let copy_result = (|| -> Result<(), CopyError> {
        loop {
            if control.cancel.is_cancelled() {
                return Err(CopyError::Cancelled);
            }
            control.pause.wait_until_resumed();
            if should_skip() {
                return Err(CopyError::Skipped);
            }
            let read = source_file
                .read(&mut buffer)
                .map_err(|source_error| CopyError::Io {
                    path: source.to_path_buf(),
                    source: source_error,
                })?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            part_file
                .write_all(&buffer[..read])
                .map_err(|source_error| CopyError::Io {
                    path: part.clone(),
                    source: source_error,
                })?;
            total += read as u64;
            on_progress(total);
        }
        part_file.flush().map_err(|source_error| CopyError::Io {
            path: part.clone(),
            source: source_error,
        })?;
        part_file.sync_all().map_err(|source_error| CopyError::Io {
            path: part.clone(),
            source: source_error,
        })?;
        if let Ok(metadata) = fs::metadata(source)
            && let Ok(modified) = metadata.modified()
        {
            let _ = fs::set_times(&part, FileTimes::new().set_modified(modified));
        }
        Ok(())
    })();

    if let Err(error) = copy_result {
        drop(part_file);
        let _ = fs::remove_file(&part);
        return Err(error);
    }

    let rename = match mode {
        DestinationMode::Replace => crate::atomic::replace(&part, dest),
        DestinationMode::NoReplace => crate::atomic::rename_no_replace(&part, dest),
    };
    rename.map_err(|source_error| {
        let _ = fs::remove_file(&part);
        if mode == DestinationMode::NoReplace && source_error.kind() == io::ErrorKind::AlreadyExists
        {
            return CopyError::Exists(dest.to_path_buf());
        }
        CopyError::Io {
            path: dest.to_path_buf(),
            source: source_error,
        }
    })?;

    Ok(CopyOutcome {
        bytes: total,
        source_hash: hasher.finish(),
        elapsed: started.elapsed(),
    })
}
