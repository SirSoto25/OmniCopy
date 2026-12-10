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
fn progress_counters_are_kept() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskCreated {
        task_id: 1,
        state: TaskState::Running,
    });
    state.apply_event(EngineEvent::Progress {
        task_id: 1,
        bytes_done: 10,
        bytes_total: 20,
        files_done: 2,
        files_skipped: 3,
        files_failed: 1,
        speed_bps: 5.0,
        eta_secs: Some(2),
    });
    let task = state.task.as_ref().unwrap();
    assert_eq!(task.files_done, 2);
    assert_eq!(task.files_skipped, 3);
    assert_eq!(task.files_failed, 1);
}

#[test]
fn log_line_sets_the_visible_error() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::LogLine {
        task_id: 1,
        line: "permission denied".to_string(),
    });
    assert_eq!(state.error.as_deref(), Some("permission denied"));
}

#[test]
fn entries_loaded_resets_scroll_and_indexes_rows() {
    let mut state = AppState {
        file_scroll_y: 500.0,
        ..AppState::default()
    };
    state.apply_event(EngineEvent::TaskCreated {
        task_id: 1,
        state: TaskState::Queued,
    });
    let entries = (0..2)
        .map(|id| EntrySnapshot {
            id,
            relative_path: format!("src/{id}.bin").into(),
            kind: EntryKind::File,
            size: 1,
            status: EntryStatus::Pending,
            source_hash: None,
            target_hash: None,
            error_message: None,
            targets: Vec::new(),
        })
        .collect();
    state.apply_event(EngineEvent::EntriesLoaded {
        task_id: 1,
        entries,
    });
    let task = state.task.as_ref().unwrap();
    assert_eq!(state.file_scroll_y, 0.0);
    assert_eq!(task.files.len(), 2);
    assert_eq!(task.index.len(), 2);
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
            targets: Vec::new(),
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
            targets: Vec::new(),
        },
    });
    assert_eq!(state.task.as_ref().unwrap().files.len(), 1);
    assert_eq!(
        state.task.as_ref().unwrap().files[0].status,
        EntryStatus::Copied
    );
}
