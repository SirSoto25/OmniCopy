use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn small_task(root: &std::path::Path, name: &str) -> NewTask {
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

fn blocking_task(root: &std::path::Path, name: &str) -> NewTask {
    let src = root.join(format!("big-{name}"));
    let dst = root.join(format!("big-dst-{name}"));
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.bin"), vec![7u8; 128 << 20]).unwrap();
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![src],
        targets: vec![dst],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn cancelling_a_queued_task_keeps_the_active_one_running() {
    let dir = tempdir().unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let first = engine
        .create_task(blocking_task(dir.path(), "first"))
        .unwrap();
    let second = engine
        .create_task(small_task(dir.path(), "second"))
        .unwrap();

    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Running,
            } if task_id == first => break,
            EngineEvent::TaskFinished { .. } => panic!("the first task finished too soon"),
            _ => {}
        }
    }
    engine.cancel_task(second).unwrap();

    let mut second_outcome = None;
    let mut first_outcome = None;
    while second_outcome.is_none() {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskFinished { task_id, outcome } if task_id == second => {
                second_outcome = Some(outcome);
            }
            EngineEvent::TaskFinished { task_id, outcome } if task_id == first => {
                first_outcome = Some(outcome);
            }
            _ => {}
        }
    }
    assert_eq!(second_outcome, Some(TaskOutcome::Cancelled));
    if let Some(outcome) = first_outcome {
        assert_eq!(outcome, TaskOutcome::Success);
    }
}

#[test]
fn queued_tasks_run_one_at_a_time_in_creation_order() {
    let dir = tempdir().unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let first = engine.create_task(small_task(dir.path(), "one")).unwrap();
    let second = engine.create_task(small_task(dir.path(), "two")).unwrap();
    let third = engine.create_task(small_task(dir.path(), "three")).unwrap();

    let mut finished = Vec::new();
    let mut active: Vec<TaskId> = Vec::new();
    let mut max_active = 0;
    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::TaskStateChanged {
                task_id,
                state: TaskState::Scanning | TaskState::Running,
            } => {
                if !active.contains(&task_id) {
                    active.push(task_id);
                }
                max_active = max_active.max(active.len());
            }
            EngineEvent::TaskFinished { task_id, outcome } => {
                assert_eq!(outcome, TaskOutcome::Success);
                finished.push(task_id);
                active.retain(|id| *id != task_id);
                if finished.len() == 3 {
                    break;
                }
            }
            _ => {}
        }
    }
    assert_eq!(max_active, 1);
    assert_eq!(finished, vec![first, second, third]);
}
