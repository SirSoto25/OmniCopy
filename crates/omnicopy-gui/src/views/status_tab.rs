use crate::app::TaskView;
use crate::format::{format_bytes, format_eta, format_speed};

pub fn status_lines(task: &TaskView) -> Vec<(String, String)> {
    let items = vec![
        ("Transferred".to_string(), format_bytes(task.bytes_done)),
        ("Total".to_string(), format_bytes(task.bytes_total)),
        (
            "Files".to_string(),
            format!("{} done / {}", task.files_done, task.totals.files),
        ),
        ("Skipped".to_string(), task.files_skipped.to_string()),
        ("Failed".to_string(), task.files_failed.to_string()),
        ("Speed".to_string(), format_speed(task.speed_bps)),
        ("ETA".to_string(), format_eta(task.eta_secs)),
    ];
    items
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
}
