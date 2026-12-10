use fs2::FileExt;
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug)]
pub enum LockError {
    AlreadyRunning,
    Io(io::Error),
}

impl fmt::Display for LockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning => write!(formatter, "another OmniCopy instance is running"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for LockError {}

impl From<io::Error> for LockError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct InstanceLock {
    _file: File,
    _key: PathBuf,
}

impl InstanceLock {
    pub fn acquire(path: &Path) -> Result<Self, LockError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(|error| {
                if is_lock_contention(&error) {
                    LockError::AlreadyRunning
                } else {
                    LockError::Io(error)
                }
            })?;
        match file.try_lock_exclusive() {
            Ok(()) => {}
            Err(error) if is_lock_contention(&error) => return Err(LockError::AlreadyRunning),
            Err(error) => return Err(LockError::Io(error)),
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
                return Err(LockError::AlreadyRunning);
            }
        }
        let _ = file.set_len(0);
        let _ = writeln!(file, "{}", std::process::id());
        Ok(Self {
            _file: file,
            _key: key,
        })
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if let Ok(mut locked) = locked_paths().lock() {
            locked.remove(&self._key);
        }
    }
}

fn locked_paths() -> &'static Mutex<HashSet<PathBuf>> {
    static LOCKED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    LOCKED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_lock_contention(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::WouldBlock {
        return true;
    }
    matches!(error.raw_os_error(), Some(32 | 33))
}
