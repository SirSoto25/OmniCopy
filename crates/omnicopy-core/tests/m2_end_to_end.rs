use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task(root: &std::path::Path, name: &str) -> NewTask {
    let src = root.join(format!("src-{name}"));
    let dst = root.join(format!("dst-{name}"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), name.as_bytes()).unwrap();
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn closing_mid_queue_pauses_the_active_task_and_keeps_the_rest_queued() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("db.sqlite");
    let big_src = dir.path().join("big-src");
    let big_dst = dir.path().join("big-dst");
    fs::create_dir_all(&big_src).unwrap();
    fs::write(big_src.join("a.bin"), vec![3u8; 128 << 20]).unwrap();

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    let first = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![big_src],
            targets: vec![big_dst],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    let second = engine.create_task(task(dir.path(), "two")).unwrap();
    let third = engine.create_task(task(dir.path(), "three")).unwrap();

    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Running,
            } if task_id == first => break,
            EngineEvent::TaskFinished { .. } => panic!("the big task finished too soon"),
            _ => {}
        }
    }
    std::thread::sleep(Duration::from_millis(20));
    drop(engine);

    let store = Store::open(&db).unwrap();
    assert_eq!(store.task(first).unwrap().state, TaskState::Paused);
    assert_eq!(store.task(second).unwrap().state, TaskState::Queued);
    assert_eq!(store.task(third).unwrap().state, TaskState::Queued);
    drop(store);

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();
    let mut finished = Vec::new();
    engine.resume(first).unwrap();
    loop {
        if let EngineEvent::TaskFinished { task_id, outcome } =
            engine.next_event(Duration::from_secs(60)).unwrap()
        {
            assert_eq!(outcome, TaskOutcome::Success);
            finished.push(task_id);
            if finished.len() == 3 {
                break;
            }
        }
    }
    assert_eq!(finished, vec![first, second, third]);
}

#[test]
fn three_queued_tasks_survive_a_restart_and_finish_in_order() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("db.sqlite");
    let ids = {
        let mut store = Store::open(&db).unwrap();
        let ids = vec![
            store.create_task(&task(dir.path(), "one")).unwrap().id,
            store.create_task(&task(dir.path(), "two")).unwrap().id,
            store.create_task(&task(dir.path(), "three")).unwrap().id,
        ];
        for id in &ids {
            store.set_task_state(*id, TaskState::Queued).unwrap();
        }
        ids
    };

    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();

    let mut finished = Vec::new();
    loop {
        if let EngineEvent::TaskFinished { task_id, outcome } =
            engine.next_event(Duration::from_secs(30)).unwrap()
        {
            assert_eq!(outcome, TaskOutcome::Success);
            finished.push(task_id);
            if finished.len() == 3 {
                break;
            }
        }
    }
    assert_eq!(finished, ids);
    assert!(dir.path().join("dst-one/src-one/a.txt").is_file());
    assert!(dir.path().join("dst-two/src-two/a.txt").is_file());
    assert!(dir.path().join("dst-three/src-three/a.txt").is_file());
}
