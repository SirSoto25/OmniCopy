use omnicopy_core::paths::{destination, part_path};
use std::path::{Path, PathBuf};

#[test]
fn joins_target_and_relative_path() {
    let got = destination(Path::new("/backup"), Path::new("Fotos/2024/a.jpg")).unwrap();
    assert_eq!(got, PathBuf::from("/backup/Fotos/2024/a.jpg"));
}

#[test]
fn rejects_parent_components() {
    assert!(destination(Path::new("/backup"), Path::new("../evil.txt")).is_err());
    assert!(destination(Path::new("/backup"), Path::new("ok/../../evil.txt")).is_err());
}

#[test]
fn rejects_absolute_relative_paths() {
    let absolute = if cfg!(windows) {
        Path::new("C:\\evil.txt")
    } else {
        Path::new("/evil.txt")
    };
    assert!(destination(Path::new("/backup"), absolute).is_err());
}

#[test]
fn part_file_is_a_sibling() {
    assert_eq!(
        part_path(Path::new("/backup/a.txt")).unwrap(),
        PathBuf::from("/backup/a.txt.omnicopy.part")
    );
}
