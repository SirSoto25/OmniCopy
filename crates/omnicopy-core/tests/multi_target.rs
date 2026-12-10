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
