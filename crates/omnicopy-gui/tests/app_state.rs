use omnicopy_core::engine::{EngineEvent, EntrySnapshot, TaskOutcome};
use omnicopy_core::model::{EntryKind, EntryStatus, TaskState};
use omnicopy_gui::app::AppState;

#[test]
fn a_task_event_creates_and_updates_the_view() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated {
        task_id: 7,
        state: TaskState::Scanning,
    });
    assert_eq!(state.task.as_ref().unwrap().id, 7);
    assert_eq!(state.task.as_ref().unwrap().state, TaskState::Scanning);

    state.apply_event(EngineEvent::Progress {
        task_id: 7,
        bytes_done: 512,
        bytes_total: 1024,
        files_done: 1,
        files_skipped: 0,
        files_failed: 0,
        speed_bps: 100.0,
        eta_secs: Some(5),
    });
    assert_eq!(state.task.as_ref().unwrap().progress, 0.5);
    assert_eq!(state.task.as_ref().unwrap().eta_secs, Some(5));
}

#[test]
fn finished_state_is_terminal_and_clears_busy() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated {
        task_id: 1,
        state: TaskState::Running,
    });
    state.apply_event(EngineEvent::TaskFinished {
        task_id: 1,
        outcome: TaskOutcome::Success,
    });
    assert_eq!(state.task.as_ref().unwrap().state, TaskState::Done);
    assert!(!state.task.as_ref().unwrap().busy);
}

#[test]
fn entry_updates_replace_the_matching_row() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated {
        task_id: 1,
        state: TaskState::Running,
    });
    state.apply_event(EngineEvent::EntriesLoaded {
        task_id: 1,
        entries: vec![EntrySnapshot {
            id: 9,
            relative_path: "src/a.txt".into(),
            kind: EntryKind::File,
            size: 3,
            status: EntryStatus::Pending,
            source_hash: None,
            target_hash: None,
            error_message: None,
        }],
    });
    state.apply_event(EngineEvent::EntryUpdated {
        task_id: 1,
        entry: EntrySnapshot {
            id: 9,
            relative_path: "src/a.txt".into(),
            kind: EntryKind::File,
            size: 3,
            status: EntryStatus::Copied,
            source_hash: Some("aa".into()),
            target_hash: Some("aa".into()),
            error_message: None,
        },
    });
    assert_eq!(state.task.as_ref().unwrap().files.len(), 1);
    assert_eq!(
        state.task.as_ref().unwrap().files[0].status,
        EntryStatus::Copied
    );
}
