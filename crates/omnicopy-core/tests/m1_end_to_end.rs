use omnicopy_core::engine::{EngineEvent, TaskOutcome, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn copies_and_verifies_a_120_file_tree() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    for d in 0..6 {
        fs::create_dir_all(src.join(format!("d{d}/nested"))).unwrap();
        for f in 0..20 {
            fs::write(
                src.join(format!("d{d}/nested/f{f}.bin")),
                vec![(d * 20 + f) as u8; 1024],
            )
            .unwrap();
        }
    }

    let engine = spawn(Store::open_in_memory().unwrap(), Arc::new(SystemPlatform)).unwrap();
    engine
        .create_task(NewTask {
            kind: TaskKind::Copy,
            sources: vec![src],
            targets: vec![dst.clone()],
            options: CopyOptions {
                threads: 4,
                verify_after_copy: true,
                ..CopyOptions::default()
            },
            path_mode: PathMode::AppendName,
        })
        .unwrap();

    let mut verified = 0;
    loop {
        match engine.next_event(Duration::from_secs(30)).unwrap() {
            EngineEvent::TaskCreated { task_id, .. } => engine.start(task_id).unwrap(),
            EngineEvent::EntryUpdated { entry, .. } if entry.status == EntryStatus::Verified => {
                verified += 1;
            }
            EngineEvent::TaskFinished { outcome, .. } => {
                assert_eq!(outcome, TaskOutcome::Success);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(verified, 120);
    assert_eq!(
        fs::read(dst.join("src/d0/nested/f0.bin")).unwrap().len(),
        1024
    );
    assert_eq!(
        fs::read(dst.join("src/d5/nested/f19.bin")).unwrap(),
        vec![119u8; 1024]
    );
}
