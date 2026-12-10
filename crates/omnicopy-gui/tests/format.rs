use omnicopy_gui::format::{format_bytes, format_eta, format_speed};

#[test]
fn bytes_use_binary_units_with_one_decimal() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(999), "999 B");
    assert_eq!(format_bytes(1536), "1.5 KB");
    assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
}

#[test]
fn speed_and_eta_are_human_readable() {
    assert_eq!(format_speed(1_048_576.0), "1.0 MB/s");
    assert_eq!(format_eta(Some(65)), "1m 05s");
    assert_eq!(format_eta(Some(5)), "5s");
    assert_eq!(format_eta(None), "--");
}
