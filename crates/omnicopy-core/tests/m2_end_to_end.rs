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
