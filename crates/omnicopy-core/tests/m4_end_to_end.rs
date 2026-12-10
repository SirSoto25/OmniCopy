use omnicopy_core::checksum::parse;
use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copy_test_save_verify_round_trip() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::write(src.join("a.txt"), b"alpha").unwrap();
    fs::write(src.join("sub/b.txt"), b"beta").unwrap();
    let db = dir.path().join("db.sqlite");
    let engine = spawn(Store::open(&db).unwrap(), Arc::new(SystemPlatform)).unwrap();

    let copied = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src.clone()],
            targets: vec![dst.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(copied, Duration::from_secs(20)),
        Some(TaskOutcome::Success)
    );

    let tested = engine.test(vec![src.clone()]).unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(tested, Duration::from_secs(20)),
        Some(TaskOutcome::Success)
    );
    let tested_entries: Vec<_> = fs::read_dir(&src)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(tested_entries.len(), 2);

    let checksums = dir.path().join("checks.sha256");
    engine
        .save_checksums(copied, checksums.clone(), HashAlgorithm::Sha256, false)
        .unwrap();
    let mut text = String::new();
    while let Some(event) = engine.next_event(Duration::from_secs(10)) {
        if let EngineEvent::LogLine { line, .. } = event {
            if line.contains("checksums written") {
                break;
            }
            text.push_str(&line);
        }
    }
    let parsed = parse(
        &fs::read_to_string(&checksums).unwrap(),
        HashAlgorithm::Sha256,
    )
    .unwrap();
    assert_eq!(parsed.len(), 2);

    fs::write(dst.join("src/sub/b.txt"), b"corrupted").unwrap();
    engine
        .verify_checksum_file(copied, checksums.clone())
        .unwrap();
    let mut verification_line = None;
    while let Some(event) = engine.next_event(Duration::from_secs(10)) {
        if let EngineEvent::LogLine { line, .. } = event
            && line.contains("checksum verification")
        {
            verification_line = Some(line);
            break;
        }
    }
    let line = verification_line.expect("verification line");
    assert!(line.contains("1 mismatched"), "{line}");

    fs::write(dst.join("src/sub/b.txt"), b"beta").unwrap();
    engine.verify_checksum_file(copied, checksums).unwrap();
    let mut clean = None;
    while let Some(event) = engine.next_event(Duration::from_secs(10)) {
        if let EngineEvent::LogLine { line, .. } = event
            && line.contains("checksum verification")
        {
            clean = Some(line);
            break;
        }
    }
    assert!(clean.unwrap().contains("0 mismatched"));
}
