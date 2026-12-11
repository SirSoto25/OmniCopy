use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn copy_task(src: &std::path::Path, dst: &std::path::Path) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src.to_path_buf()],
        targets: vec![dst.to_path_buf()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn test_mode_reads_sources_without_writing() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let before: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let _id = engine.test(vec![src.clone()]).unwrap();
    let mut tested = 0;
    let mut observed = 0;
    while let Some(event) = engine.next_event(Duration::from_secs(2)) {
        observed += 1;
        match event {
            EngineEvent::EntryUpdated { entry, .. } => {
                if entry.status == EntryStatus::Tested {
                    tested += 1;
                }
                if entry.status == EntryStatus::Error {
                    panic!("test error: {:?}", entry.error_message);
                }
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            other => eprintln!("event: {other:?}"),
        }
    }
    assert!(observed > 0, "no events at all");
    assert_eq!(tested, 1);
    let after: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn verify_finishes_and_updates_the_task_state() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.create_task(copy_task(&src, &dst)).unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    engine.verify(id).unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    drop(engine);
    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().kind, TaskKind::Verify);
    assert_eq!(store.task(id).unwrap().state, TaskState::Done);
}

#[test]
fn verify_detects_a_corrupted_target() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();

    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine.create_task(copy_task(&src, &dst)).unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    fs::write(dst.join("src/a.txt"), b"abd").unwrap();
    engine.verify(id).unwrap();
    let mut mismatched = false;
    while let Some(event) = engine.next_event(Duration::from_secs(5)) {
        match event {
            EngineEvent::EntryUpdated { entry, .. } => {
                eprintln!(
                    "entry: {} {:?}",
                    entry.relative_path.display(),
                    entry.status
                );
                if entry.status == EntryStatus::Mismatch {
                    assert_eq!(
                        entry.source_hash.as_deref(),
                        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                    );
                    mismatched = true;
                }
            }
            EngineEvent::TaskFinished { .. } => break,
            other => eprintln!("event: {other:?}"),
        }
    }
    assert!(mismatched, "no mismatch reported");
    drop(engine);
    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Done);
}

#[test]
fn verify_checks_every_target() {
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
            targets: vec![a.clone(), b.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    fs::write(b.join("src/x.txt"), b"abd").unwrap();
    engine.verify(id).unwrap();
    let mut mismatched = false;
    while let Some(event) = engine.next_event(Duration::from_secs(5)) {
        match event {
            EngineEvent::EntryUpdated { entry, .. } => {
                if entry.status == EntryStatus::Mismatch
                    || entry
                        .targets
                        .iter()
                        .any(|target| target.status == EntryStatus::Mismatch)
                {
                    mismatched = true;
                }
            }
            EngineEvent::TaskFinished { .. } => break,
            other => eprintln!("event: {other:?}"),
        }
    }
    assert!(mismatched, "the corrupted second target was not detected");
}
