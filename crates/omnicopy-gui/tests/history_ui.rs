use omnicopy_core::engine::{EngineEvent, TaskSummary};
use omnicopy_core::model::{TaskState, Totals};
use omnicopy_gui::app::AppState;

fn summary(id: i64) -> TaskSummary {
    TaskSummary {
        id,
        state: TaskState::Done,
        sources: vec![format!("/src/{id}").into()],
        targets: vec![format!("/dst/{id}").into()],
        totals: Totals::default(),
        created_at: id,
    }
}

#[test]
fn task_list_replaces_the_sidebar_and_keeps_the_selection() {
    let mut state = AppState {
        selected: Some(2),
        ..AppState::default()
    };
    state.apply_event(EngineEvent::TaskList {
        tasks: vec![summary(1), summary(2)],
    });
    assert_eq!(state.tasks.len(), 2);
    assert_eq!(state.selected, Some(2));
    state.apply_event(EngineEvent::TaskList {
        tasks: vec![summary(1)],
    });
    assert_eq!(state.selected, None);
}

#[test]
fn task_selected_marks_the_current_task() {
    let mut state = AppState::default();
    state.apply_event(EngineEvent::TaskSelected { task_id: 7 });
    assert_eq!(state.selected, Some(7));
    assert_eq!(state.task.as_ref().unwrap().id, 7);
}
