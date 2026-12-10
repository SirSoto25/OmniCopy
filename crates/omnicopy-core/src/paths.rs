use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("relative path must not be empty")]
    Empty,
    #[error("relative path must not escape the target: {0}")]
    Escapes(PathBuf),
    #[error("path has no file name: {0}")]
    NoFileName(PathBuf),
}

pub fn destination(target: &Path, relative: &Path) -> Result<PathBuf, PathError> {
    if relative.as_os_str().is_empty() {
        return Err(PathError::Empty);
    }
    for component in relative.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathError::Escapes(relative.to_path_buf()));
            }
        }
    }
    Ok(target.join(relative))
}

pub fn part_path(dest: &Path) -> Result<PathBuf, PathError> {
    let name = dest
        .file_name()
        .ok_or_else(|| PathError::NoFileName(dest.to_path_buf()))?;
    let mut part = dest.to_path_buf();
    part.set_file_name(format!("{}.omnicopy.part", name.to_string_lossy()));
    Ok(part)
}
