use omnicopy_core::atomic::{rename_no_replace, replace};
use std::fs;
use std::io::ErrorKind;
use tempfile::tempdir;

#[test]
fn rename_no_replace_refuses_an_existing_target() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    let error = rename_no_replace(&from, &to).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&to).unwrap(), b"old");
    assert!(from.exists());
}

#[test]
fn rename_no_replace_moves_when_free() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    rename_no_replace(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"new");
    assert!(!from.exists());
}

#[test]
fn replace_overwrites() {
    let dir = tempdir().unwrap();
    let from = dir.path().join("a.part");
    let to = dir.path().join("a.txt");
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    replace(&from, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"new");
}
