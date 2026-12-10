use omnicopy_core::conflict::{ConflictDecision, FileMeta, decide, free_name};
use omnicopy_core::model::{ConflictPolicy, CopyOptions, Preferences};
use std::fs;
use tempfile::tempdir;

fn meta(size: u64, modified_ms: i64) -> FileMeta {
    FileMeta {
        size,
        modified_ms: Some(modified_ms),
    }
}

#[test]
fn basic_policies() {
    assert_eq!(
        decide(ConflictPolicy::Ask, meta(1, 10), meta(1, 5)),
        ConflictDecision::Ask
    );
    assert_eq!(
        decide(ConflictPolicy::Overwrite, meta(1, 10), meta(1, 5)),
        ConflictDecision::Write
    );
    assert_eq!(
        decide(ConflictPolicy::Skip, meta(1, 10), meta(1, 5)),
        ConflictDecision::Skip
    );
    assert_eq!(
        decide(ConflictPolicy::KeepBoth, meta(1, 10), meta(1, 5)),
        ConflictDecision::RenameIncoming
    );
    assert_eq!(
        decide(ConflictPolicy::RenameIncoming, meta(1, 10), meta(1, 5)),
        ConflictDecision::RenameIncoming
    );
    assert_eq!(
        decide(ConflictPolicy::RenameTarget, meta(1, 10), meta(1, 5)),
        ConflictDecision::RenameTargetThenWrite
    );
}

#[test]
fn conditional_policies() {
    assert_eq!(
        decide(ConflictPolicy::OverwriteOlder, meta(1, 20), meta(1, 10)),
        ConflictDecision::Write
    );
    assert_eq!(
        decide(ConflictPolicy::OverwriteOlder, meta(1, 10), meta(1, 20)),
        ConflictDecision::Skip
    );
    assert_eq!(
        decide(ConflictPolicy::OverwriteSmaller, meta(9, 10), meta(1, 10)),
        ConflictDecision::Write
    );
    assert_eq!(
        decide(ConflictPolicy::OverwriteSmaller, meta(1, 10), meta(9, 10)),
        ConflictDecision::Skip
    );
    assert_eq!(
        decide(
            ConflictPolicy::OverwriteDifferentSize,
            meta(2, 10),
            meta(1, 10)
        ),
        ConflictDecision::Write
    );
    assert_eq!(
        decide(
            ConflictPolicy::OverwriteDifferentSize,
            meta(1, 10),
            meta(1, 10)
        ),
        ConflictDecision::Skip
    );
    assert_eq!(
        decide(ConflictPolicy::RenameTargetOlder, meta(1, 20), meta(1, 10)),
        ConflictDecision::RenameTargetThenWrite
    );
    assert_eq!(
        decide(ConflictPolicy::RenameTargetOlder, meta(1, 10), meta(1, 20)),
        ConflictDecision::Skip
    );
    assert_eq!(
        decide(
            ConflictPolicy::RenameTargetDifferentTime,
            meta(1, 20),
            meta(1, 10)
        ),
        ConflictDecision::RenameTargetThenWrite
    );
    assert_eq!(
        decide(
            ConflictPolicy::RenameTargetDifferentTime,
            meta(1, 10),
            meta(1, 10)
        ),
        ConflictDecision::Skip
    );
}

#[test]
fn m2_json_defaults_collision_policy() {
    let options: CopyOptions = serde_json::from_str(
        r#"{"chunk_bytes":1048576,"buffers_per_worker":2,"threads":4,"verify_after_copy":true,"algorithm":"sha256","overwrite":true}"#,
    )
    .unwrap();
    assert_eq!(options.collision_policy, ConflictPolicy::Overwrite);
    let preferences: Preferences = serde_json::from_str(
        r#"{"verify_after_copy":true,"threads":4,"algorithm":"sha256","history_days":7}"#,
    )
    .unwrap();
    assert_eq!(preferences.collision_policy, ConflictPolicy::Ask);
}

#[test]
fn missing_and_zero_mtime_are_equal_for_different_time() {
    assert_eq!(
        decide(
            ConflictPolicy::RenameTargetDifferentTime,
            FileMeta {
                size: 1,
                modified_ms: None
            },
            FileMeta {
                size: 1,
                modified_ms: Some(0)
            }
        ),
        ConflictDecision::Skip
    );
}

#[test]
fn free_name_skips_existing_siblings() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, b"x").unwrap();
    let second = free_name(&path);
    assert_eq!(second, dir.path().join("a (2).txt"));
    fs::write(&second, b"x").unwrap();
    assert_eq!(free_name(&path), dir.path().join("a (3).txt"));
}
