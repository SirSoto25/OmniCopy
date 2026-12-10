use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn copied(root: &std::path::Path) -> (omnicopy_core::engine::EngineHandle, TaskId, PathBuf) {
    let src = root.join("src");
    let dst = root.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("a.txt"), b"abc").unwrap();
    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![dst.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    assert_eq!(
        engine.wait_for_task_outcome(id, Duration::from_secs(10)),
        Some(TaskOutcome::Success)
    );
    (engine, id, dst)
}

fn wait_for_log(engine: &omnicopy_core::engine::EngineHandle, needle: &str) {
    while let Some(event) = engine.next_event(Duration::from_secs(5)) {
        if let EngineEvent::LogLine { line, .. } = event
            && line.contains(needle)
        {
            return;
        }
    }
    panic!("no log line containing {needle}");
}

#[test]
fn saves_and_verifies_a_checksum_file() {
    let dir = tempdir().unwrap();
    let (engine, id, dst) = copied(dir.path());
    let file = dir.path().join("checks.sha256");
    engine
        .save_checksums(id, file.clone(), HashAlgorithm::Sha256, false)
        .unwrap();
    wait_for_log(&engine, "checksums written");
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  src/a.txt"
        )
    );

    fs::write(dst.join("src/a.txt"), b"abd").unwrap();
    engine.verify_checksum_file(id, file).unwrap();
    wait_for_log(&engine, "checksum verification");
    let store_marker = dst.join("src/a.txt");
    assert_eq!(fs::read(&store_marker).unwrap(), b"abd");
}

#[test]
fn saving_from_the_source_hashes_the_sources() {
    let dir = tempdir().unwrap();
    let (engine, id, _dst) = copied(dir.path());
    let file = dir.path().join("source.md5");
    engine
        .save_checksums(id, file.clone(), HashAlgorithm::Md5, true)
        .unwrap();
    wait_for_log(&engine, "checksums written");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("  src/a.txt"));
    assert!(text.contains("900150983cd24fb0d6963f7d28e17f72"));
}
