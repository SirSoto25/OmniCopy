use crate::model::HashAlgorithm;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksumEntry {
    pub hash: String,
    pub relative_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksumFile {
    pub algorithm: HashAlgorithm,
    pub entries: Vec<ChecksumEntry>,
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("line {number}: {reason}")]
    Line { number: usize, reason: String },
}

pub fn extension_for(algorithm: HashAlgorithm) -> &'static str {
    match algorithm {
        HashAlgorithm::Crc32 => "sfv",
        HashAlgorithm::Md5 => "md5",
        HashAlgorithm::Sha1 => "sha1",
        HashAlgorithm::Sha256 => "sha256",
        HashAlgorithm::Blake3 => "blake3",
    }
}

pub fn algorithm_for_extension(extension: &str) -> Option<HashAlgorithm> {
    match extension
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "sfv" | "crc32" | "crc" => Some(HashAlgorithm::Crc32),
        "md5" => Some(HashAlgorithm::Md5),
        "sha1" => Some(HashAlgorithm::Sha1),
        "sha256" | "sha-256" => Some(HashAlgorithm::Sha256),
        "blake3" | "b3" => Some(HashAlgorithm::Blake3),
        _ => None,
    }
}

pub fn hash_length(algorithm: HashAlgorithm) -> usize {
    match algorithm {
        HashAlgorithm::Crc32 => 8,
        HashAlgorithm::Md5 => 32,
        HashAlgorithm::Sha1 => 40,
        HashAlgorithm::Sha256 | HashAlgorithm::Blake3 => 64,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChecksumVerdict {
    pub checked: u32,
    pub mismatched: u32,
    pub missing: u32,
    pub parse_error: bool,
}

impl ChecksumVerdict {
    pub fn failed(self) -> bool {
        self.parse_error || self.mismatched > 0 || self.missing > 0
    }
}

pub fn verify_text(
    text: &str,
    root: &Path,
    algorithm: HashAlgorithm,
) -> Result<ChecksumVerdict, ParseError> {
    let entries = parse(text, algorithm)?;
    let cancel = crate::cancel::CancelToken::default();
    let mut verdict = ChecksumVerdict::default();
    for entry in entries {
        let path = root.join(entry.relative_path.trim_start_matches(['/', '\\']));
        let candidate = if path.exists() {
            path
        } else {
            match Path::new(&entry.relative_path).file_name() {
                Some(name) => root.join(name),
                None => path,
            }
        };
        match crate::hash::verify_file(&candidate, &entry.hash, algorithm, &cancel) {
            Ok(true) => verdict.checked += 1,
            Ok(false) if candidate.exists() => verdict.mismatched += 1,
            _ => verdict.missing += 1,
        }
    }
    Ok(verdict)
}

pub fn verify_file_at(
    file: &Path,
    root: &Path,
    algorithm_override: Option<HashAlgorithm>,
) -> Result<ChecksumVerdict, VerifyError> {
    let text = std::fs::read_to_string(file).map_err(|source| VerifyError::Io {
        path: file.to_path_buf(),
        source,
    })?;
    let algorithm = algorithm_override
        .or_else(|| algorithm_for_extension(&file.extension()?.to_string_lossy()))
        .unwrap_or(HashAlgorithm::Sha256);
    verify_text(&text, root, algorithm).map_err(|error| VerifyError::Parse(error.to_string()))
}

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("io error at {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid checksum file: {0}")]
    Parse(String),
}

pub fn render(algorithm: HashAlgorithm, entries: &[(String, String)]) -> String {
    let expected = hash_length(algorithm);
    let mut out = String::new();
    for (hash, relative_path) in entries {
        if hash.len() != expected {
            continue;
        }
        out.push_str(hash);
        out.push_str("  ");
        out.push_str(relative_path);
        out.push('\n');
    }
    out
}

pub fn parse(text: &str, algorithm: HashAlgorithm) -> Result<Vec<ChecksumEntry>, ParseError> {
    let expected = hash_length(algorithm);
    let mut entries = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let (hash, rest) = match line.find("  ") {
            Some(position) => (&line[..position], &line[position + 2..]),
            None => match line.find(" *") {
                Some(position) => (&line[..position], &line[position + 2..]),
                None => {
                    if line.chars().all(|character| character.is_ascii_hexdigit()) {
                        (line, "")
                    } else {
                        return Err(ParseError::Line {
                            number: index + 1,
                            reason: "expected <hash>  <path>".to_string(),
                        });
                    }
                }
            },
        };
        let hash = hash.trim();
        if hash.len() != expected || !hash.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err(ParseError::Line {
                number: index + 1,
                reason: format!("invalid {expected}-character hash"),
            });
        }
        entries.push(ChecksumEntry {
            hash: hash.to_ascii_lowercase(),
            relative_path: rest.trim().to_string(),
        });
    }
    Ok(entries)
}

pub fn parse_from_clipboard(text: &str) -> Option<(HashAlgorithm, Vec<ChecksumEntry>)> {
    let line = text.trim().lines().next()?.trim();
    if line.is_empty() {
        return None;
    }
    let (hash, rest) = match line.find("  ") {
        Some(position) => (&line[..position], &line[position + 2..]),
        None => match line.find(" *") {
            Some(position) => (&line[..position], &line[position + 2..]),
            None => (line, ""),
        },
    };
    let hash = hash.trim();
    if !hash.chars().all(|character| character.is_ascii_hexdigit()) {
        return None;
    }
    let algorithm = match hash.len() {
        8 => HashAlgorithm::Crc32,
        32 => HashAlgorithm::Md5,
        40 => HashAlgorithm::Sha1,
        64 => HashAlgorithm::Sha256,
        _ => return None,
    };
    Some((
        algorithm,
        vec![ChecksumEntry {
            hash: hash.to_ascii_lowercase(),
            relative_path: rest.trim().to_string(),
        }],
    ))
}
