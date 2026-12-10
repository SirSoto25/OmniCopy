use omnicopy_core::model::{CopyOptions, HashAlgorithm, TaskState};

#[test]
fn copy_options_defaults_are_the_documented_values() {
    let options = CopyOptions::default();
    assert_eq!(options.chunk_bytes, 1 << 20);
    assert_eq!(options.buffers_per_worker, 2);
    assert_eq!(options.threads, 4);
    assert!(options.verify_after_copy);
    assert_eq!(options.algorithm, HashAlgorithm::Sha256);
    assert!(options.overwrite);
}

#[test]
fn only_done_failed_cancelled_are_terminal() {
    for state in [TaskState::Done, TaskState::Failed, TaskState::Cancelled] {
        assert!(state.is_terminal(), "{state:?} should be terminal");
    }
    for state in [
        TaskState::Queued,
        TaskState::Scanning,
        TaskState::Running,
        TaskState::Paused,
        TaskState::Stopping,
        TaskState::Verifying,
    ] {
        assert!(!state.is_terminal(), "{state:?} should not be terminal");
    }
}
