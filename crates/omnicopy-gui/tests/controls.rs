use omnicopy_core::model::TaskState;
use omnicopy_gui::app::ControlState;

#[test]
fn start_is_enabled_only_with_a_queued_task() {
    assert!(ControlState::new(TaskState::Queued, true).can_start());
    assert!(!ControlState::new(TaskState::Running, true).can_start());
    assert!(!ControlState::new(TaskState::Queued, false).can_start());
}

#[test]
fn pause_and_stop_follow_the_task_state() {
    assert!(ControlState::new(TaskState::Running, true).can_pause());
    assert!(!ControlState::new(TaskState::Paused, true).can_pause());
    assert!(ControlState::new(TaskState::Paused, true).can_resume());
    assert!(ControlState::new(TaskState::Running, true).can_stop());
    assert!(!ControlState::new(TaskState::Done, true).can_stop());
}

#[test]
fn skip_requires_an_active_transfer() {
    assert!(ControlState::new(TaskState::Running, true).can_skip());
    assert!(!ControlState::new(TaskState::Scanning, true).can_skip());
}
