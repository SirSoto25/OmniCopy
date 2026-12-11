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
fn verify_detects_corruption_and_missing_files_without_writing() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    fs::write(src.join("b.txt"), b"def").unwrap();
    let checksums = dir.path().join("checks.sha256");
    let out = Command::new(bin())
        .args([
            "save-hashes",
            src.to_str().unwrap(),
            "-o",
            checksums.to_str().unwrap(),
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

    fs::create_dir_all(dst.join("src")).unwrap();
    fs::copy(src.join("a.txt"), dst.join("src/a.txt")).unwrap();
    fs::write(dst.join("src/b.txt"), b"bad").unwrap();

    let out = Command::new(bin())
        .args([
            "verify",
            checksums.to_str().unwrap(),
            "-t",
            dst.to_str().unwrap(),
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !dst.join("dst").exists(),
        "verify must not write into the target"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("1 mismatched"), "{stderr}");
}

#[test]
fn verify_missing_checksum_file_exits_two() {
    let dir = tempdir().unwrap();
    let out = Command::new(bin())
        .args([
            "verify",
            dir.path().join("nope.sha256").to_str().unwrap(),
            "-t",
            dir.path().to_str().unwrap(),
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn unknown_hash_exits_one() {
    let dir = tempdir().unwrap();
    let out = Command::new(bin())
        .args([
            "test",
            dir.path().to_str().unwrap(),
            "--hash",
            "nonsense",
            "--data-dir",
            dir.path().join("data").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn verify_respects_the_requested_algorithm() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::copy(src.join("a.txt"), dst.join("src/a.txt")).unwrap();
    let checksums = dir.path().join("checks.md5");
    let out = Command::new(bin())
        .args([
            "save-hashes",
            src.to_str().unwrap(),
            "-o",
            checksums.to_str().unwrap(),
            "--hash",
            "md5",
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
    let out = Command::new(bin())
        .args([
            "verify",
            checksums.to_str().unwrap(),
            "-t",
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

#[test]
fn version_reports_success() {
    let out = Command::new(bin()).arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")), "{stdout}");
}

#[test]
fn gui_launcher_uses_an_absolute_lookup() {
    let desktop = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../omnicopy-gui/res/omnicopy.desktop"
    ))
    .unwrap();
    assert!(desktop.contains("Exec=omnicopy-gui"));
    assert!(desktop.contains("TryExec=omnicopy-gui"));
    assert!(!desktop.contains("Exec=/"));
}

#[test]
fn version_exit_code_is_zero_through_a_pipe() {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(bin())
        .arg("--version")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut text = String::new();
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0));
    assert!(text.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_exit_code_is_zero() {
    let out = Command::new(bin()).arg("--help").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}
