use omnicopy_core::model::{Preferences, UiTheme};

#[test]
fn preferences_default_to_system_ui_theme() {
    let prefs = Preferences::default();
    assert_eq!(prefs.ui_theme, UiTheme::System);
    let json = serde_json::to_value(&prefs).unwrap();
    assert_eq!(json["ui_theme"], "system");
}

#[test]
fn preferences_without_ui_theme_deserialize_to_system() {
    let mut value = serde_json::to_value(Preferences::default()).unwrap();
    value.as_object_mut().unwrap().remove("ui_theme");
    let parsed: Preferences = serde_json::from_value(value).unwrap();
    assert_eq!(parsed.ui_theme, UiTheme::System);
}

#[test]
fn explicit_ui_theme_round_trips() {
    let prefs = Preferences {
        ui_theme: UiTheme::Dark,
        ..Preferences::default()
    };
    let parsed: Preferences =
        serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
    assert_eq!(parsed.ui_theme, UiTheme::Dark);
}
