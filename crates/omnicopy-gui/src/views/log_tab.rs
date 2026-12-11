const BLOCKS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

pub fn format_elapsed(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    }
}

pub fn log_lines(samples: &[u64], max: usize) -> Vec<String> {
    let peak = samples.iter().copied().max().unwrap_or(0).max(1);
    let line: String = samples
        .iter()
        .map(|sample| {
            let index =
                ((*sample as f64 / peak as f64) * (BLOCKS.len() - 1) as f64).round() as usize;
            BLOCKS[index.min(BLOCKS.len() - 1)]
        })
        .collect();
    let mut lines = vec![line];
    lines.truncate(max);
    lines
}
