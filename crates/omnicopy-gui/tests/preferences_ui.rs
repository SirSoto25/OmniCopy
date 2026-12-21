use omnicopy_core::engine::EngineEvent;
use omnicopy_core::model::{ConflictPolicy, HashAlgorithm, OnFinish, Preferences, UiTheme};
use omnicopy_gui::app::AppState;

#[test]
fn preferences_event_replaces_draft_and_saved() {
    let mut state = AppState::default();
    let prefs = Preferences {
        verify_after_copy: false,
        threads: 8,
        algorithm: HashAlgorithm::Blake3,
        history_days: 1,
        collision_policy: ConflictPolicy::Skip,
        on_finish: OnFinish::KeepOpen,
        ui_theme: UiTheme::System,
    };
    state.apply_event(EngineEvent::PreferencesChanged {
        preferences: prefs.clone(),
    });
    assert_eq!(state.preferences, prefs);
    assert_eq!(state.preferences_draft, prefs);
}

#[test]
fn copy_options_follow_the_preferences() {
    let prefs = Preferences {
        verify_after_copy: false,
        threads: 2,
        algorithm: HashAlgorithm::Md5,
        history_days: 0,
        collision_policy: ConflictPolicy::Skip,
        on_finish: OnFinish::KeepOpen,
        ui_theme: UiTheme::System,
    };
    let options = prefs.copy_options();
    assert!(!options.verify_after_copy);
    assert_eq!(options.threads, 2);
    assert_eq!(options.algorithm, HashAlgorithm::Md5);
}
