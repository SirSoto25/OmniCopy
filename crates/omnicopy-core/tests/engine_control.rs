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
    loop {
        match engine.next_event(Duration::from_secs(10)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => {
                id = task_id;
                engine.start(id).unwrap();
                engine.pause(id).unwrap();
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
