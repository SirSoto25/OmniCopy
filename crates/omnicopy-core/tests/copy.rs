use omnicopy_core::cancel::CancelToken;
use omnicopy_core::copy::{CopyControl, CopyError, copy_file};
use omnicopy_core::model::CopyOptions;
use omnicopy_core::paths::part_path;
use std::fs;
use std::time::Duration;
use tempfile::tempdir;

fn options(chunk: usize) -> CopyOptions {
    CopyOptions {
        chunk_bytes: chunk,
        verify_after_copy: false,
        ..CopyOptions::default()
    }
}

#[test]
fn copies_file_reports_bytes_and_removes_the_part() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("a.txt");
    let dst = dir.path().join("out/a.txt");
    fs::write(&src, b"hello world").unwrap();

    let out = copy_file(
        &src,
        &dst,
        dir.path(),
        &options(4),
        &CopyControl::default(),
        &|| false,
        |_| {},
    )
    .unwrap();

    assert_eq!(fs::read(&dst).unwrap(), b"hello world");
    assert_eq!(out.bytes, 11);
    assert_eq!(
        out.source_hash,
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn cancel_mid_file_keeps_the_old_destination_and_removes_the_part() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![7u8; 8 << 20]).unwrap();
    fs::write(&dst, b"old").unwrap();

    let control = CopyControl::default();
    let cancel = control.cancel.clone();
    let result = copy_file(
        &src,
        &dst,
        dir.path(),
        &options(64 << 10),
        &control,
        &|| false,
        |done| {
            if done > 0 {
                cancel.cancel();
            }
        },
    );

    assert!(matches!(result, Err(CopyError::Cancelled)));
    assert_eq!(fs::read(&dst).unwrap(), b"old");
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn skip_signal_abandons_the_file_without_touching_the_destination() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![1u8; 8 << 20]).unwrap();

    let calls = std::cell::Cell::new(0u32);
    let result = copy_file(
        &src,
        &dst,
        dir.path(),
        &options(64 << 10),
        &CopyControl::default(),
        &|| {
            calls.set(calls.get() + 1);
            calls.get() > 1
        },
        |_| {},
    );

    assert!(matches!(result, Err(CopyError::Skipped)));
    assert!(!dst.exists());
    assert!(!part_path(&dst).unwrap().exists());
}

#[test]
fn pause_blocks_until_resumed() {
    use std::sync::mpsc;
    let dir = tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let dst = dir.path().join("out.bin");
    fs::write(&src, vec![2u8; 8 << 20]).unwrap();

    let control = CopyControl::default();
    control.pause.pause();
    let (tx, rx) = mpsc::channel();
    let worker = control.clone();
    let source = src.clone();
    let destination = dst.clone();
    let root = dir.path().to_path_buf();
    std::thread::spawn(move || {
        let result = copy_file(
            &source,
            &destination,
            &root,
            &options(64 << 10),
            &worker,
            &|| false,
            |_| {},
        );
        tx.send(result.map(|outcome| outcome.bytes)).unwrap();
    });

    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    control.pause.resume();
    let bytes = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(bytes, 8 << 20);
}

#[test]
fn preserves_modification_time() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("a.txt");
    let dst = dir.path().join("b.txt");
    fs::write(&src, b"x").unwrap();
    let stamp = std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::set_times(&src, fs::FileTimes::new().set_modified(stamp)).unwrap();

    copy_file(
        &src,
        &dst,
        dir.path(),
        &options(1024),
        &CopyControl::default(),
        &|| false,
        |_| {},
    )
    .unwrap();
    assert_eq!(fs::metadata(&dst).unwrap().modified().unwrap(), stamp);
}

#[test]
fn overwrite_replaces_the_existing_destination() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("a.txt");
    let dst = dir.path().join("b.txt");
    fs::write(&src, b"new").unwrap();
    fs::write(&dst, b"old").unwrap();

    copy_file(
        &src,
        &dst,
        dir.path(),
        &options(1024),
        &CopyControl::default(),
        &|| false,
        |_| {},
    )
    .unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"new");
}

#[cfg(unix)]
#[test]
fn refuses_to_write_through_a_symlink_in_the_target() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let target = dir.path().join("target");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&target).unwrap();
    fs::create_dir_all(&outside).unwrap();
    symlink(&outside, target.join("src")).unwrap();

    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"escape").unwrap();

    let result = copy_file(
        &src.join("a.txt"),
        &target.join("src/a.txt"),
        &target,
        &options(1024),
        &CopyControl::default(),
        &|| false,
        |_| {},
    );
    assert!(matches!(result, Err(CopyError::PathEscape(_))));
    assert!(!outside.join("a.txt").exists());
}

#[test]
fn cancel_token_is_shared_by_clones() {
    let token = CancelToken::default();
    let clone = token.clone();
    clone.cancel();
    assert!(token.is_cancelled());
}
