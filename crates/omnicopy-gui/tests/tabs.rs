use omnicopy_gui::app::TaskView;
use omnicopy_gui::views::log_tab::{format_elapsed, log_lines};
use omnicopy_gui::views::status_tab::status_lines;

#[test]
fn elapsed_formats_minutes_and_seconds() {
    assert_eq!(format_elapsed(65_000), "1m 05s");
    assert_eq!(format_elapsed(3_600_000), "1h 00m");
    assert_eq!(format_elapsed(500), "0s");
}

#[test]
fn status_lines_report_speed_eta_and_counters() {
    let task = TaskView {
        bytes_done: 512,
        bytes_total: 1024,
        files_done: 3,
        files_skipped: 1,
        files_failed: 2,
        speed_bps: 2048.0,
        eta_secs: Some(10),
        ..TaskView::default()
    };
    let lines = status_lines(&task);
    assert!(
        lines
            .iter()
            .any(|(label, value)| label == "Speed" && value.contains("2.0 KB/s"))
    );
    assert!(
        lines
            .iter()
            .any(|(label, value)| label == "Files" && value.contains('3'))
    );
    assert!(!lines.is_empty());
}

#[test]
fn log_lines_are_bounded() {
    assert_eq!(log_lines(&[1, 2, 3], 1).len(), 1);
    assert!(log_lines(&[1, 2, 3], 0).is_empty());
}

#[test]
fn log_graph_scales_to_seven_levels() {
    let lines = log_lines(&[0, 10, 20, 30, 40, 50, 60, 70], 8);
    assert_eq!(lines[0], "▁▂▃▄▅▆▇█");
}
