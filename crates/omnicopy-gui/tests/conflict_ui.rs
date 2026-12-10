use omnicopy_core::engine::{ConflictFile, EngineEvent};
use omnicopy_core::model::ConflictPolicy;
use omnicopy_gui::app::AppState;

fn file(path: &str, size: u64) -> ConflictFile {
    ConflictFile {
        path: path.into(),
        size,
        modified_ms: Some(1),
    }
}

#[test]
fn conflict_event_opens_the_panel_and_resolution_closes_it() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::ConflictRequested {
        task_id: 1,
        entry_id: 2,
        incoming: file("/src/a.txt", 10),
        existing: file("/dst/a.txt", 20),
    });
    assert_eq!(state.conflict.as_ref().unwrap().entry_id, 2);
    state.resolve_conflict(ConflictPolicy::Skip, false);
    assert!(state.conflict.is_none());
}
