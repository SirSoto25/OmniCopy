use crate::model::EntryStatus;
use crate::store::{StoredEntry, TaskRecord};
use std::fmt::Write as _;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Html,
    Csv,
    Txt,
}

pub fn render_report(
    task: &TaskRecord,
    entries: &[StoredEntry],
    format: ReportFormat,
    only_failed: bool,
) -> String {
    let filtered: Vec<&StoredEntry> = entries
        .iter()
        .filter(|entry| !only_failed || is_failure(entry.status))
        .collect();
    match format {
        ReportFormat::Html => render_html(task, &filtered),
        ReportFormat::Csv => render_csv(&filtered),
        ReportFormat::Txt => render_txt(task, &filtered),
    }
}

pub fn write_report(
    path: &Path,
    task: &TaskRecord,
    entries: &[StoredEntry],
    format: ReportFormat,
    only_failed: bool,
) -> std::io::Result<()> {
    std::fs::write(path, render_report(task, entries, format, only_failed))
}

fn is_failure(status: EntryStatus) -> bool {
    matches!(
        status,
        EntryStatus::Error | EntryStatus::Mismatch | EntryStatus::ScanError | EntryStatus::Skipped
    )
}

fn target_hash(entry: &StoredEntry) -> String {
    entry
        .targets
        .first()
        .and_then(|target| target.target_hash.clone())
        .unwrap_or_default()
}

fn render_csv(entries: &[&StoredEntry]) -> String {
    let mut out = String::from("status,path,size,source_hash,target_hash,error\n");
    for entry in entries {
        let fields = [
            entry.status.as_str().to_string(),
            entry.relative_path.display().to_string(),
            entry.size.to_string(),
            entry.source_hash.clone().unwrap_or_default(),
            target_hash(entry),
            entry.error_message.clone().unwrap_or_default(),
        ];
        let line: Vec<String> = fields.iter().map(|field| csv_field(field)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

fn csv_field(value: &str) -> String {
    if value
        .chars()
        .any(|character| matches!(character, ',' | '"' | '\n' | '\r'))
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn render_html(task: &TaskRecord, entries: &[&StoredEntry]) -> String {
    let mut out = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>OmniCopy report</title></head><body>",
    );
    let _ = write!(
        out,
        "<h1>OmniCopy report</h1><p>Task {} · {} · {}</p>",
        task.id,
        task.kind.as_str(),
        task.state.as_str()
    );
    out.push_str(
        "<table><thead><tr><th>Status</th><th>Path</th><th>Size</th>\
         <th>Source hash</th><th>Target hash</th><th>Error</th></tr></thead><tbody>",
    );
    for entry in entries {
        let _ = write!(
            out,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape_html(entry.status.as_str()),
            escape_html(&entry.relative_path.display().to_string()),
            entry.size,
            escape_html(entry.source_hash.as_deref().unwrap_or("")),
            escape_html(&target_hash(entry)),
            escape_html(entry.error_message.as_deref().unwrap_or(""))
        );
    }
    out.push_str("</tbody></table></body></html>");
    out
}

fn render_txt(task: &TaskRecord, entries: &[&StoredEntry]) -> String {
    let mut out = format!(
        "OmniCopy report\ntask #{}\t{}\t{}\nstatus\tpath\terror\n",
        task.id,
        task.kind.as_str(),
        task.state.as_str()
    );
    for entry in entries {
        let _ = writeln!(
            out,
            "{}\t{}\t{}",
            entry.status.as_str(),
            entry.relative_path.display(),
            entry.error_message.as_deref().unwrap_or("")
        );
    }
    out
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
