use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn a_copied_entry_is_not_copied_again_on_resume() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(src.join("b.txt"), b"bee").unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(dst.join("src/a.txt"), b"keep").unwrap();

    let db = dir.path().join("db.sqlite");
    let mut store = Store::open(&db).unwrap();
    let task = store
        .create_task(&NewTask {
            kind: TaskKind::Copy,
            sources: vec![src.clone()],
            targets: vec![dst.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let entries = vec![
        EntryDraft {
            source_root: src.clone(),
            source_path: src.join("a.txt"),
            relative_path: "src/a.txt".into(),
            kind: EntryKind::File,
            size: 3,
            mtime_ms: None,
            attributes: None,
            error: None,
        },
        EntryDraft {
            source_root: src.clone(),
            source_path: src.join("b.txt"),
            relative_path: "src/b.txt".into(),
            kind: EntryKind::File,
            size: 3,
            mtime_ms: None,
            attributes: None,
            error: None,
        },
    ];
    store
        .insert_entries(task.id, &task.targets, &entries)
        .unwrap();
    let first = store.entries(task.id).unwrap().remove(0);
    store
        .set_entry_status(first.id, EntryStatus::Copied, None)
        .unwrap();
    store
        .set_task_totals(
            task.id,
            Totals {
                files: 2,
                folders: 1,
                bytes: 6,
            },
        )
        .unwrap();
    store.set_task_state(task.id, TaskState::Paused).unwrap();
    drop(store);

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();
    engine.resume(task.id).unwrap();

    loop {
        if let EngineEvent::TaskFinished { outcome, .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            assert_eq!(outcome, TaskOutcome::Success);
            break;
        }
    }
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"keep");
    assert_eq!(fs::read(dst.join("src/b.txt")).unwrap(), b"bee");
}
