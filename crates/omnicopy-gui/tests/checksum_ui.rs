use omnicopy_core::checksum::extension_for;
use omnicopy_core::model::HashAlgorithm;
use omnicopy_gui::app::AppState;

#[test]
fn checksum_extension_matches_the_algorithm() {
    assert_eq!(extension_for(HashAlgorithm::Sha256), "sha256");
    assert_eq!(extension_for(HashAlgorithm::Crc32), "sfv");
}

#[test]
fn prepare_test_clears_the_target_and_sets_test_mode() {
    let mut state = AppState {
        target: Some("/tmp/out".into()),
        ..AppState::default()
    };
    state.prepare_test();
    assert!(state.test_mode);
    assert!(state.target.is_none());
}

#[test]
fn leaving_test_mode_restores_copy() {
    let mut state = AppState::default();
    state.prepare_test();
    state.prepare_copy();
    assert!(!state.test_mode);
}
