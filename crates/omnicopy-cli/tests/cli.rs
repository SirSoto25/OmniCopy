use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_omnicopy")
}

#[test]
fn copy_succeeds_and_exits_zero() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .args([
            "copy",
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn json_mode_prints_events() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .args([
            "copy",
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
            "--json",
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"TaskFinished\""), "{stdout}");
    assert!(stdout.contains("\"success\""), "{stdout}");
}

#[test]
fn test_mode_exits_zero_without_a_target() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .args([
            "test",
            src.to_str().unwrap(),
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!dir.path().join("dst").exists());
}

#[test]
fn test_is_headless_without_a_display() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let out = Command::new(bin())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .args([
            "test",
            src.to_str().unwrap(),
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn unknown_operation_exits_one() {
    let out = Command::new(bin()).args(["frobnicate"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn missing_target_exits_one() {
    let out = Command::new(bin()).args(["copy", "/tmp"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}
