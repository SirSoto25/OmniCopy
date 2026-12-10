use omnicopy_core::cancel::CancelToken;
use omnicopy_core::model::{EntryKind, PathMode};
use omnicopy_core::scan::scan_task;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn rels(scanned: &omnicopy_core::scan::Scanned) -> Vec<String> {
    let mut v: Vec<_> = scanned
        .entries
        .iter()
        .map(|entry| entry.relative_path.to_string_lossy().replace('\\', "/"))
        .collect();
    v.sort();
    v
}

#[test]
fn scans_files_dirs_and_empty_dirs() {
    let src = tempdir().unwrap();
    let root = src.path().join("Fotos");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(root.join("a.jpg"), b"aaa").unwrap();
    fs::write(root.join("sub/b.jpg"), b"bb").unwrap();

    let scanned = scan_task(
        std::slice::from_ref(&root),
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();

    assert_eq!(
        rels(&scanned),
        vec![
            "Fotos".to_string(),
            "Fotos/a.jpg".into(),
            "Fotos/empty".into(),
            "Fotos/sub".into(),
            "Fotos/sub/b.jpg".into(),
        ]
    );
    assert_eq!(scanned.totals.files, 2);
    assert_eq!(scanned.totals.folders, 3);
    assert_eq!(scanned.totals.bytes, 5);
}

#[test]
fn accepts_file_roots() {
    let src = tempdir().unwrap();
    let file = src.path().join("a.txt");
    fs::write(&file, b"hi").unwrap();
    let scanned = scan_task(
        &[file],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    assert_eq!(rels(&scanned), vec!["a.txt".to_string()]);
    assert_eq!(scanned.entries[0].kind, EntryKind::File);
}

#[test]
fn duplicate_destinations_are_renamed_not_overwritten() {
    let src = tempdir().unwrap();
    fs::create_dir_all(src.path().join("x")).unwrap();
    fs::create_dir_all(src.path().join("y")).unwrap();
    let a = src.path().join("x/a.txt");
    let b = src.path().join("y/a.txt");
    fs::write(&a, b"one").unwrap();
    fs::write(&b, b"two").unwrap();

    let scanned = scan_task(
        &[a, b],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    assert_eq!(
        rels(&scanned),
        vec!["a (2).txt".to_string(), "a.txt".to_string()]
    );
    assert_eq!(
        scanned
            .entries
            .iter()
            .filter(|entry| entry.relative_path.to_string_lossy().contains("(2)"))
            .count(),
        1
    );
}

#[test]
fn append_source_path_keeps_the_parent_chain() {
    #[cfg(unix)]
    {
        let src = tempdir().unwrap();
        let nested = src.path().join("home/user/Fotos");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("a.jpg"), b"a").unwrap();
        let scanned = scan_task(
            &[nested],
            Path::new("/backup"),
            PathMode::AppendSourcePath,
            &CancelToken::default(),
            |_| {},
        )
        .unwrap();
        assert!(
            rels(&scanned)
                .iter()
                .any(|rel| rel.ends_with("home/user/Fotos/a.jpg"))
        );
    }
}

#[test]
fn same_named_directory_roots_do_not_merge() {
    let src = tempdir().unwrap();
    let first = src.path().join("a/Fotos");
    let second = src.path().join("b/Fotos");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("one.txt"), b"one").unwrap();
    fs::write(second.join("two.txt"), b"two").unwrap();

    let scanned = scan_task(
        &[first, second],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    assert_eq!(
        rels(&scanned),
        vec![
            "Fotos".to_string(),
            "Fotos (2)".into(),
            "Fotos (2)/two.txt".into(),
            "Fotos/one.txt".into(),
        ]
    );
}

#[cfg(windows)]
#[test]
fn case_only_collisions_are_renamed_on_windows() {
    let src = tempdir().unwrap();
    let first = src.path().join("x/A.txt");
    let second = src.path().join("y/a.txt");
    fs::create_dir_all(first.parent().unwrap()).unwrap();
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    fs::write(&first, b"one").unwrap();
    fs::write(&second, b"two").unwrap();

    let scanned = scan_task(
        &[first, second],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    let names: Vec<_> = scanned
        .entries
        .iter()
        .map(|entry| entry.relative_path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.iter().any(|name| name.contains("(2)")), "{names:?}");
}

#[test]
fn cancellation_stops_the_walk() {
    let src = tempdir().unwrap();
    fs::write(src.path().join("a.txt"), b"a").unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    let result = scan_task(
        &[src.path().to_path_buf()],
        Path::new("/backup"),
        PathMode::AppendName,
        &cancel,
        |_| {},
    );
    assert!(matches!(
        result,
        Err(omnicopy_core::scan::ScanError::Cancelled)
    ));
}

#[cfg(unix)]
#[test]
fn unreadable_directory_becomes_an_issue_not_a_failure() {
    use std::os::unix::fs::PermissionsExt;
    let src = tempdir().unwrap();
    let locked = src.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    let scanned = scan_task(
        &[src.path().to_path_buf()],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    assert!(scanned.issues >= 1);
    assert!(scanned.entries.iter().any(|entry| entry.error.is_some()));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn dangling_symlink_is_a_scan_error_not_a_fatal_error() {
    use std::os::unix::fs::symlink;
    let src = tempdir().unwrap();
    fs::write(src.path().join("good.txt"), b"x").unwrap();
    symlink(src.path().join("missing"), src.path().join("dangling")).unwrap();

    let scanned = scan_task(
        &[src.path().to_path_buf()],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    let dangling = scanned
        .entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("dangling"))
        .unwrap();
    assert!(dangling.error.is_some());
    let good = scanned
        .entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("good.txt"))
        .unwrap();
    assert!(good.error.is_none());
    assert_eq!(scanned.totals.files, 1);
}

#[cfg(unix)]
#[test]
fn file_symlinks_are_copied_as_content_and_directory_symlinks_are_skipped() {
    use std::os::unix::fs::symlink;
    let src = tempdir().unwrap();
    fs::write(src.path().join("real.txt"), b"real").unwrap();
    symlink(src.path().join("real.txt"), src.path().join("link.txt")).unwrap();
    symlink(src.path().join("real"), src.path().join("dirlink")).unwrap();
    let _ = fs::create_dir_all(src.path().join("real"));

    let scanned = scan_task(
        &[src.path().to_path_buf()],
        Path::new("/backup"),
        PathMode::AppendName,
        &CancelToken::default(),
        |_| {},
    )
    .unwrap();
    let link = scanned
        .entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("link.txt"))
        .unwrap();
    assert_eq!(link.kind, EntryKind::File);
    assert_eq!(link.size, 4);
    assert_eq!(link.error, None);
    let dirlink = scanned
        .entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("dirlink"))
        .unwrap();
    assert!(dirlink.error.is_some());
}
