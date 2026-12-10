use crate::cancel::CancelToken;
use crate::model::HashAlgorithm;
use md5::Digest;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum HashError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cancelled")]
    Cancelled,
}

enum HasherInner {
    Crc32(crc32fast::Hasher),
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Blake3(Box<blake3::Hasher>),
}

pub struct StreamHasher {
    inner: HasherInner,
}

impl StreamHasher {
    pub fn new(algorithm: HashAlgorithm) -> Self {
        let inner = match algorithm {
            HashAlgorithm::Crc32 => HasherInner::Crc32(crc32fast::Hasher::new()),
            HashAlgorithm::Md5 => HasherInner::Md5(md5::Md5::new()),
            HashAlgorithm::Sha1 => HasherInner::Sha1(sha1::Sha1::new()),
            HashAlgorithm::Sha256 => HasherInner::Sha256(sha2::Sha256::new()),
            HashAlgorithm::Blake3 => HasherInner::Blake3(Box::new(blake3::Hasher::new())),
        };
        Self { inner }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        match &mut self.inner {
            HasherInner::Crc32(hasher) => hasher.update(bytes),
            HasherInner::Md5(hasher) => hasher.update(bytes),
            HasherInner::Sha1(hasher) => hasher.update(bytes),
            HasherInner::Sha256(hasher) => hasher.update(bytes),
            HasherInner::Blake3(hasher) => {
                hasher.update(bytes);
            }
        }
    }

    pub fn finish(self) -> String {
        match self.inner {
            HasherInner::Crc32(hasher) => format!("{:08x}", hasher.finalize()),
            HasherInner::Md5(hasher) => hex::encode(hasher.finalize()),
            HasherInner::Sha1(hasher) => hex::encode(hasher.finalize()),
            HasherInner::Sha256(hasher) => hex::encode(hasher.finalize()),
            HasherInner::Blake3(hasher) => hasher.finalize().to_hex().to_string(),
        }
    }
}

pub fn hash_bytes(algorithm: HashAlgorithm, bytes: &[u8]) -> String {
    let mut hasher = StreamHasher::new(algorithm);
    hasher.update(bytes);
    hasher.finish()
}

pub fn hash_file(
    path: &Path,
    algorithm: HashAlgorithm,
    cancel: &CancelToken,
    mut on_chunk: impl FnMut(u64),
) -> Result<String, HashError> {
    let mut file = File::open(path).map_err(|source| HashError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = StreamHasher::new(algorithm);
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return Err(HashError::Cancelled);
        }
        let read = file.read(&mut buffer).map_err(|source| HashError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        on_chunk(read as u64);
    }
    Ok(hasher.finish())
}

pub fn verify_file(
    path: &Path,
    expected_hex: &str,
    algorithm: HashAlgorithm,
    cancel: &CancelToken,
) -> Result<bool, HashError> {
    let actual = hash_file(path, algorithm, cancel, |_| {})?;
    Ok(actual.eq_ignore_ascii_case(expected_hex))
}
