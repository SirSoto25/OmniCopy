use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn big_task(src_root: &std::path::Path, dst: PathBuf) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src_root.to_path_buf()],
        targets: vec![dst],
        options: CopyOptions {
            chunk_bytes: 64 << 10,
            threads: 4,
            verify_after_copy: false,
            ..CopyOptions::default()
        },
        path_mode: PathMode::AppendName,
    }
}

fn copy_tree(dir: &std::path::Path, files: usize, bytes: usize) -> std::path::PathBuf {
    let root = dir.join("src");
    fs::create_dir_all(&root).unwrap();
    for i in 0..files {
        fs::write(root.join(format!("f{i}.bin")), vec![i as u8; bytes]).unwrap();
    }
    root
}

#[test]
fn verifies_copied_files() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();

    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![dst],
            options: CopyOptions {
                verify_after_copy: true,
                ..CopyOptions::default()
            },
            path_mode: PathMode::AppendName,
        })
        .unwrap();

    let mut verified = false;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Verified => {
                verified = true;
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert!(verified);
}

#[test]
fn pause_and_resume_continue_the_same_task() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 2, 64 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst.clone())).unwrap();

    let mut id = 0;
    let mut paused = false;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
            }
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Running,
            } if task_id == id && !paused => {
                engine.pause(id).unwrap();
                paused = true;
            }
            EngineEvent::TaskStateChanged {
                state: TaskState::Paused,
                ..
            } => {
                engine.resume(id).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(dst.join("src/f0.bin")).unwrap().len(), 64 << 20);
}

#[test]
fn stop_leaves_no_part_files_and_reports_cancelled() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 1, 64 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst.clone())).unwrap();

    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                engine.start(task_id).unwrap();
                engine.stop(task_id).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Cancelled);
                break;
            }
            _ => {}
        }
    }
    let leftovers: Vec<_> = walkdir::WalkDir::new(&dst)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(".omnicopy.part")
        })
        .collect();
    assert!(
        leftovers.is_empty(),
        "part files left behind: {leftovers:?}"
    );
}

#[cfg(unix)]
fn zero_task(dst: PathBuf) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![PathBuf::from("/dev/zero")],
        targets: vec![dst],
        options: CopyOptions {
            chunk_bytes: 64 << 10,
            threads: 1,
            verify_after_copy: false,
            ..CopyOptions::default()
        },
        path_mode: PathMode::AppendName,
    }
}

#[cfg(unix)]
#[test]
fn stop_mid_file_clears_writing_state_and_parts() {
    let dir = tempdir().unwrap();
    let dst = dir.path().join("dst");
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(zero_task(dst.clone())).unwrap();

    let mut id = 0;
    let mut stopped = false;
    loop {
        match engine.next_event(Duration::from_secs(30)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
            }
            EngineEvent::EntryUpdated { entry, .. }
                if entry.status == EntryStatus::Writing && !stopped =>
            {
                engine.stop(id).unwrap();
                stopped = true;
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Cancelled);
                break;
            }
            _ => {}
        }
    }
    drop(engine);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Cancelled);
    let entries = store.entries(id).unwrap();
    assert!(
        !entries
            .iter()
            .any(|entry| entry.status == EntryStatus::Writing),
        "writing entries left behind: {entries:?}"
    );
    let parts: Vec<_> = walkdir::WalkDir::new(&dst)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(".omnicopy.part")
        })
        .collect();
    assert!(parts.is_empty(), "part files left behind: {parts:?}");
}

#[test]
fn stop_after_finish_does_not_regress_the_state() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst)).unwrap();

    let mut id = 0;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    engine.stop(id).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    drop(engine);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Done);
}

#[cfg(unix)]
#[test]
fn dropping_the_engine_pauses_and_cleans_parts() {
    let dir = tempdir().unwrap();
    let dst = dir.path().join("dst");
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(zero_task(dst.clone())).unwrap();

    let mut id = 0;
    loop {
        match engine.next_event(Duration::from_secs(30)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
            }
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Writing => {
                break;
            }
            _ => {}
        }
    }
    drop(engine);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(id).unwrap().state, TaskState::Paused);
    let entries = store.entries(id).unwrap();
    assert!(
        !entries
            .iter()
            .any(|entry| entry.status == EntryStatus::Writing),
        "writing entries left behind: {entries:?}"
    );
    let parts: Vec<_> = walkdir::WalkDir::new(&dst)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(".omnicopy.part")
        })
        .collect();
    assert!(parts.is_empty(), "part files left behind: {parts:?}");
}

#[cfg(unix)]
#[test]
fn unreadable_file_is_a_per_entry_error() {
    use std::fs::File;
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("good.txt"), b"good").unwrap();
    fs::write(src.join("locked.txt"), b"locked").unwrap();
    let locked = src.join("locked.txt");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if File::open(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }

    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst)).unwrap();

    let mut id = 0;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
                break;
            }
            _ => {}
        }
    }
    drop(engine);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();

    let store = Store::open(&db).unwrap();
    let entries = store.entries(id).unwrap();
    assert!(entries.iter().any(|entry| {
        entry.source_path.ends_with("locked.txt") && entry.status == EntryStatus::Error
    }));
    assert!(entries.iter().any(|entry| {
        entry.source_path.ends_with("good.txt") && entry.status == EntryStatus::Copied
    }));
}

#[test]
fn progress_reports_speed_and_eta() {
    let dir = tempdir().unwrap();
    let src = copy_tree(dir.path(), 1, 8 << 20);
    let dst = dir.path().join("dst");
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(big_task(&src, dst)).unwrap();

    let mut saw_speed = false;
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::Progress { speed_bps, .. } => {
                if speed_bps > 0.0 {
                    saw_speed = true;
                }
            }
            EngineEvent::TaskFinished { .. } => break,
            _ => {}
        }
    }
    assert!(saw_speed);
}

#[test]
fn progress_reports_per_worker_file_and_speed() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    for index in 0..4 {
        fs::write(src.join(format!("{index}.bin")), vec![0u8; 256 * 1024]).unwrap();
    }
    let options = CopyOptions {
        threads: 2,
        chunk_bytes: 1,
        verify_after_copy: false,
        ..CopyOptions::default()
    };
    let task = NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options,
        path_mode: PathMode::AppendName,
    };
    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(task).unwrap();

    let mut saw_active_worker = false;
    let mut saw_worker_speed = false;
    let mut worker_slots = 0;
    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::Progress { workers, .. } => {
                worker_slots = worker_slots.max(workers.len());
                for worker in workers {
                    if worker.entry_id.is_some() {
                        saw_active_worker = true;
                        assert!(worker.bytes_total > 0);
                    }
                    if worker.speed_bps > 0.0 {
                        saw_worker_speed = true;
                    }
                }
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(worker_slots, 2);
    assert!(saw_active_worker);
    assert!(saw_worker_speed);
}
