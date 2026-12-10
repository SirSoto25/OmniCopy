use omnicopy_core::engine::{TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copies_to_every_target_and_marks_partial_when_one_fails() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let good = dir.path().join("good");
    let blocked = dir.path().join("blocked");
    fs::write(&blocked, b"not a directory").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![good.clone(), blocked],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let outcome = engine
        .wait_for_task_outcome(id, Duration::from_secs(10))
        .unwrap();
    assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
    assert_eq!(fs::read(good.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn move_deletes_the_source_only_when_all_targets_succeed() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let good = dir.path().join("good");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Move,
            sources: vec![src.clone()],
            targets: vec![good.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    assert!(!src.join("a.txt").exists());
    assert_eq!(fs::read(good.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn move_keeps_the_source_when_a_target_fails() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let good = dir.path().join("good");
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    fs::write(&blocked, b"not a directory").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Move,
            sources: vec![src.clone()],
            targets: vec![good.clone(), blocked],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::CompletedWithErrors)
    );
    assert!(src.join("a.txt").exists());
    assert_eq!(fs::read(good.join("src/a.txt")).unwrap(), b"abc");
}

#[test]
fn move_with_a_skipped_target_keeps_the_source() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(a.join("src")).unwrap();
    fs::create_dir_all(b.join("src")).unwrap();
    fs::write(src.join("x.txt"), b"new").unwrap();
    fs::write(b.join("src/x.txt"), b"old").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Move,
            sources: vec![src.clone()],
            targets: vec![a.clone(), b.clone()],
            options: CopyOptions {
                collision_policy: ConflictPolicy::Skip,
                ..CopyOptions::default()
            },
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::CompletedWithErrors)
    );
    assert!(src.join("x.txt").exists(), "the source must survive a skip");
    assert_eq!(fs::read(b.join("src/x.txt")).unwrap(), b"old");
}

#[test]
fn per_target_hash_is_stored_without_verification() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("x.txt"), b"abc").unwrap();
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![a, b],
            options: CopyOptions {
                verify_after_copy: false,
                ..CopyOptions::default()
            },
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    drop(engine);
    let store = Store::open(&db).unwrap();
    let entries = store.entries(id).unwrap();
    let file = entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("x.txt"))
        .unwrap();
    assert_eq!(file.targets.len(), 2);
    for target in &file.targets {
        assert_eq!(
            target.target_hash.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            "{target:?}"
        );
    }
}
