use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn new_task(src: PathBuf, dst: PathBuf) -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions {
            verify_after_copy: false,
            ..CopyOptions::default()
        },
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn creates_scans_and_copies_a_tree() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("Fotos");
    let dst = dir.path().join("backup");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::create_dir_all(src.join("empty")).unwrap();
    fs::write(src.join("a.jpg"), b"aaa").unwrap();
    fs::write(src.join("sub/b.jpg"), b"bb").unwrap();

    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(new_task(src.clone(), dst.clone()))
        .unwrap();

    let mut task_id = 0;
    let mut saw_scanning = false;
    loop {
        let event = engine
            .next_event(Duration::from_secs(10))
            .expect("event timed out");
        match event {
            EngineEvent::TaskCreated { task_id: id, .. } => {
                task_id = id;
                engine.start(id).unwrap();
            }
            EngineEvent::TaskStateChanged {
                state: TaskState::Scanning,
                ..
            } => saw_scanning = true,
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }

    assert!(task_id > 0);
    assert!(saw_scanning);
    assert_eq!(fs::read(dst.join("Fotos/a.jpg")).unwrap(), b"aaa");
    assert_eq!(fs::read(dst.join("Fotos/sub/b.jpg")).unwrap(), b"bb");
    assert!(dst.join("Fotos/empty").is_dir());
}

#[cfg(unix)]
#[test]
fn unreadable_directory_is_recorded_and_the_task_completes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(src.join("ok")).unwrap();
    fs::create_dir_all(src.join("locked")).unwrap();
    fs::write(src.join("ok/a.txt"), b"a").unwrap();
    fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();

    let store = Store::open_in_memory().unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.create_task(new_task(src.clone(), dst)).unwrap();
    let mut statuses = Vec::new();
    loop {
        match engine
            .next_event(Duration::from_secs(10))
            .expect("event timed out")
        {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::EntriesLoaded { entries, .. } => {
                statuses.extend(entries.iter().map(|entry| entry.status));
            }
            EngineEvent::EntryUpdated { entry, .. } => statuses.push(entry.status),
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
                break;
            }
            _ => {}
        }
    }
    assert!(statuses.contains(&EntryStatus::ScanError));
    fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
}
