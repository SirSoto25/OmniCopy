use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copies_and_moves_to_two_targets() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let src2 = dir.path().join("src2");
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&src2).unwrap();
    fs::write(src.join("one.txt"), b"one").unwrap();
    fs::write(src2.join("two.txt"), b"two").unwrap();
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();

    let copy = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src.clone()],
            targets: vec![a.clone(), b.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(copy, Duration::from_secs(20)),
        Some(TaskOutcome::Success)
    );
    let move_task = engine
        .create_task(NewTask {
            kind: TaskKind::Move,
            sources: vec![src2.clone()],
            targets: vec![a.clone(), b.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(move_task, Duration::from_secs(20)),
        Some(TaskOutcome::Success)
    );
    assert!(!src2.join("two.txt").exists());
    assert_eq!(fs::read(a.join("src2/two.txt")).unwrap(), b"two");
    assert_eq!(fs::read(b.join("src2/two.txt")).unwrap(), b"two");

    drop(engine);
    let store = Store::open(&db).unwrap();
    let entries = store.entries(copy).unwrap();
    let file = entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("one.txt"))
        .unwrap();
    assert_eq!(file.targets.len(), 2);
    for target in &file.targets {
        assert!(
            matches!(target.status, EntryStatus::Copied | EntryStatus::Verified),
            "{:?}",
            target
        );
        assert!(target.target_hash.is_some() || target.status == EntryStatus::Copied);
    }
}

#[test]
fn no_replace_atomic_function_is_used_for_conflict_renames() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let a = dir.path().join("a");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(a.join("src")).unwrap();
    fs::write(src.join("x.txt"), b"new").unwrap();
    fs::write(a.join("src/x.txt"), b"old").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let _id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![a.clone()],
            options: CopyOptions {
                collision_policy: ConflictPolicy::KeepBoth,
                ..CopyOptions::default()
            },
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let mut renamed = None;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::EntryDestRenamed { dest_path, .. } => renamed = Some(dest_path),
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert_eq!(fs::read(a.join("src/x.txt")).unwrap(), b"old");
    assert!(renamed.unwrap().to_string_lossy().ends_with("x (2).txt"));
    assert_eq!(fs::read(a.join("src/x (2).txt")).unwrap(), b"new");
}
