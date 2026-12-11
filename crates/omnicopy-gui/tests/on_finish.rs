use omnicopy_core::model::{OnFinish, Preferences};
use omnicopy_gui::app::{AppState, should_finish};

#[test]
fn on_finish_defaults_to_keep_open() {
    assert_eq!(Preferences::default().on_finish, OnFinish::KeepOpen);
}

#[test]
fn finish_actions_are_skipped_when_keeping_open() {
    let mut state = AppState::default();
    state.preferences.on_finish = OnFinish::KeepOpen;
    state.queue_idle = true;
    assert_eq!(should_finish(&state), None);
}

#[test]
fn finish_actions_require_an_idle_queue_and_a_success() {
    let mut state = AppState::default();
    state.preferences.on_finish = OnFinish::Shutdown;
    state.last_outcome = Some(omnicopy_core::engine::TaskOutcome::Success);
    state.queue_idle = false;
    assert_eq!(should_finish(&state), None);
    state.queue_idle = true;
    assert_eq!(should_finish(&state), Some(OnFinish::Shutdown));
    state.last_outcome = Some(omnicopy_core::engine::TaskOutcome::CompletedWithErrors);
    assert_eq!(should_finish(&state), None);
}

#[test]
fn the_on_finish_cycle_advances() {
    use omnicopy_gui::app::next_on_finish;
    assert_eq!(next_on_finish(OnFinish::KeepOpen), OnFinish::CloseApp);
    assert_eq!(next_on_finish(OnFinish::CloseApp), OnFinish::Shutdown);
    assert_eq!(next_on_finish(OnFinish::Shutdown), OnFinish::Sleep);
    assert_eq!(next_on_finish(OnFinish::Sleep), OnFinish::Hibernate);
    assert_eq!(next_on_finish(OnFinish::Hibernate), OnFinish::KeepOpen);
}
