use omnicopy_gui::virtual_list::visible_range;

#[test]
fn empty_list_has_an_empty_range() {
    assert_eq!(visible_range(0.0, 280.0, 28.0, 0, 6), 0..0);
}

#[test]
fn top_of_the_list_includes_overscan_after() {
    assert_eq!(visible_range(0.0, 280.0, 28.0, 100_000, 6), 0..17);
}

#[test]
fn middle_scroll_tracks_the_window() {
    let range = visible_range(28.0 * 1000.0, 280.0, 28.0, 100_000, 6);
    assert_eq!(range, 994..1017);
}

#[test]
fn bottom_of_the_list_clamps_to_total() {
    let max_scroll = 28.0 * 100_000.0 - 280.0;
    assert_eq!(
        visible_range(max_scroll, 280.0, 28.0, 100_000, 6),
        99_984..100_000
    );
}
