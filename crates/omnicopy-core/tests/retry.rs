#![cfg(unix)]

use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[cfg(unix)]
#[test]
fn retry_failed_recopies_the_readable_file() {
    use std::fs::File;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("locked.txt"), b"x").unwrap();
    let locked = src.join("locked.txt");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if File::open(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    let id = engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src.clone()],
            targets: vec![dst.clone()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    loop {
        if let EngineEvent::TaskFinished { outcome, .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            assert_eq!(outcome, TaskOutcome::CompletedWithErrors);
            break;
        }
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    engine.retry_failed(id).unwrap();
    loop {
        if let EngineEvent::TaskFinished { outcome, .. } =
            engine.next_event(Duration::from_secs(10)).unwrap()
        {
            assert_eq!(outcome, TaskOutcome::Success);
            break;
        }
    }
    assert_eq!(fs::read(dst.join("src/locked.txt")).unwrap(), b"x");
}
