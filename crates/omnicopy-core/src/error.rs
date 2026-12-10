use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("store error: {0}")]
    Store(String),
    #[error("engine error: {0}")]
    Engine(String),
    #[error("cancelled")]
    Cancelled,
    #[error("engine busy")]
    Busy,
}
