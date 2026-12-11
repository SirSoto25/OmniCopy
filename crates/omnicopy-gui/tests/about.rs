use omnicopy_gui::views::about::about_lines;

#[test]
fn about_reports_the_crate_version_and_the_notice() {
    let lines = about_lines();
    assert!(
        lines
            .iter()
            .any(|(label, value)| *label == "Version" && value == env!("CARGO_PKG_VERSION"))
    );
    assert!(
        lines
            .iter()
            .any(|(label, value)| *label == "Notice" && value.contains("not affiliated"))
    );
    assert!(lines.iter().any(|(label, _)| *label == "License"));
    assert!(
        lines
            .iter()
            .any(|(label, value)| *label == "License" && value.contains("MIT"))
    );
}
