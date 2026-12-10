use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task(src: &std::path::Path, dst: &std::path::Path, policy: ConflictPolicy) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src.to_path_buf()],
        targets: vec![dst.to_path_buf()],
        options: CopyOptions {
            collision_policy: policy,
            ..CopyOptions::default()
        },
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn ask_then_skip_keeps_the_destination() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(task(&src, &dst, ConflictPolicy::Ask))
        .unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::ConflictRequested {
                task_id, entry_id, ..
            } => {
                engine
                    .resolve_conflict(task_id, entry_id, ConflictPolicy::Skip, false)
                    .unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
}

#[test]
fn apply_all_resolves_the_remaining_conflicts() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(src.join(name), b"new").unwrap();
        fs::write(dst.join("src").join(name), b"old").unwrap();
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(NewTask {
            options: CopyOptions {
                threads: 4,
                collision_policy: ConflictPolicy::Ask,
                ..CopyOptions::default()
            },
            ..task(&src, &dst, ConflictPolicy::Ask)
        })
        .unwrap();

    let mut conflicts = 0;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::ConflictRequested {
                task_id, entry_id, ..
            } => {
                conflicts += 1;
                engine
                    .resolve_conflict(task_id, entry_id, ConflictPolicy::Overwrite, true)
                    .unwrap();
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert_eq!(conflicts, 1);
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        assert_eq!(fs::read(dst.join("src").join(name)).unwrap(), b"new");
    }
}

#[test]
fn rename_target_preserves_the_existing_file() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(task(&src, &dst, ConflictPolicy::RenameTarget))
        .unwrap();
    loop {
        if let EngineEvent::TaskFinished { .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            break;
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"new");
    assert_eq!(fs::read(dst.join("src/a (2).txt")).unwrap(), b"old");
}

#[test]
fn stop_while_a_conflict_is_pending_does_not_hang() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(src.join(name), b"new").unwrap();
        fs::write(dst.join("src").join(name), b"old").unwrap();
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            options: CopyOptions {
                threads: 4,
                collision_policy: ConflictPolicy::Ask,
                ..CopyOptions::default()
            },
            ..task(&src, &dst, ConflictPolicy::Ask)
        })
        .unwrap();
    loop {
        if let EngineEvent::ConflictRequested { task_id, .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            engine.stop(task_id).unwrap();
            break;
        }
    }
    loop {
        if let EngineEvent::TaskFinished { task_id, outcome } =
            engine.next_event(Duration::from_secs(5)).unwrap()
            && task_id == id
        {
            assert_eq!(outcome, TaskOutcome::Cancelled);
            break;
        }
    }
}

#[test]
fn dropping_the_engine_unblocks_a_pending_conflict() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();
    let db = dir.path().join("db.sqlite");

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(task(&src, &dst, ConflictPolicy::Ask))
        .unwrap();
    loop {
        if let EngineEvent::ConflictRequested { .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            break;
        }
    }
    drop(engine);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Paused);
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
}

#[test]
fn keep_both_writes_a_second_file() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(task(&src, &dst, ConflictPolicy::Ask))
        .unwrap();
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::ConflictRequested {
                task_id, entry_id, ..
            } => {
                engine
                    .resolve_conflict(task_id, entry_id, ConflictPolicy::KeepBoth, false)
                    .unwrap();
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dst.join("src/a (2).txt")).unwrap(), b"new");
    drop(engine);
    let store = Store::open(&db).unwrap();
    let entries = store.entries(id).unwrap();
    let entry = entries
        .iter()
        .find(|entry| entry.relative_path.to_string_lossy().ends_with("a.txt"))
        .unwrap();
    assert!(
        entry.targets[0]
            .dest_path
            .to_string_lossy()
            .ends_with("a (2).txt"),
        "{:?}",
        entry.targets[0].dest_path
    );
}
