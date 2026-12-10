use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::report::ReportFormat;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use tempfile::tempdir;

fn new_task(src: &std::path::Path, dst: &std::path::Path, policy: ConflictPolicy) -> NewTask {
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

fn run(engine: &omnicopy_core::engine::EngineHandle, id: TaskId) -> TaskOutcome {
    loop {
        match engine.next_event(Duration::from_secs(20)).unwrap() {
            EngineEvent::ConflictRequested {
                task_id, entry_id, ..
            } if task_id == id => {
                engine
                    .resolve_conflict(task_id, entry_id, ConflictPolicy::KeepBoth, false)
                    .unwrap();
            }
            EngineEvent::TaskFinished { task_id, outcome } if task_id == id => {
                return outcome;
            }
            _ => {}
        }
    }
}

#[test]
fn three_policies_and_a_report() {
    let dir = tempdir().unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();

    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dst.join("src")).unwrap();
    fs::write(src.join("a.txt"), b"new").unwrap();
    fs::write(dst.join("src/a.txt"), b"old").unwrap();

    let ask = engine
        .create_task(new_task(&src, &dst, ConflictPolicy::Ask))
        .unwrap();
    assert_eq!(run(&engine, ask), TaskOutcome::Success);
    assert_eq!(fs::read(dst.join("src/a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dst.join("src/a (2).txt")).unwrap(), b"new");

    let old_dst = dir.path().join("old");
    fs::create_dir_all(old_dst.join("src")).unwrap();
    fs::write(old_dst.join("src/a.txt"), b"old").unwrap();
    fs::set_times(
        old_dst.join("src/a.txt"),
        fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(1_000)),
    )
    .unwrap();
    fs::set_times(
        src.join("a.txt"),
        fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(2_000)),
    )
    .unwrap();
    let older = engine
        .create_task(new_task(&src, &old_dst, ConflictPolicy::OverwriteOlder))
        .unwrap();
    assert_eq!(run(&engine, older), TaskOutcome::Success);
    assert_eq!(fs::read(old_dst.join("src/a.txt")).unwrap(), b"new");

    let skip_dst = dir.path().join("skip");
    fs::create_dir_all(skip_dst.join("src")).unwrap();
    fs::write(skip_dst.join("src/a.txt"), b"keep").unwrap();
    let skip = engine
        .create_task(new_task(&src, &skip_dst, ConflictPolicy::Skip))
        .unwrap();
    assert_eq!(run(&engine, skip), TaskOutcome::Success);
    assert_eq!(fs::read(skip_dst.join("src/a.txt")).unwrap(), b"keep");

    let report = dir.path().join("report.csv");
    engine
        .export_report(ask, report.clone(), ReportFormat::Csv, false)
        .unwrap();
    loop {
        if let EngineEvent::LogLine { line, .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
            && line.contains("report written")
        {
            break;
        }
    }
    let csv = fs::read_to_string(&report).unwrap();
    assert!(csv.contains("src/a.txt"));
    assert!(csv.contains("verified"));
}
