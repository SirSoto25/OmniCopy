use omnicopy_core::model::*;
use omnicopy_core::report::{ReportFormat, render_report};
use omnicopy_core::store::{Store, StoredEntry, TaskRecord};

fn setup() -> (TaskRecord, Vec<StoredEntry>) {
    let mut store = Store::open_in_memory().unwrap();
    let created = store
        .create_task(&NewTask {
            kind: TaskKind::Copy,
            sources: vec!["/src".into()],
            targets: vec!["/dst".into()],
            options: CopyOptions::default(),
            path_mode: PathMode::AppendName,
        })
        .unwrap();
    store
        .insert_entries(
            created.id,
            &created.targets,
            &[EntryDraft {
                source_root: "/src".into(),
                source_path: "/src/a.txt".into(),
                relative_path: "src/a.txt".into(),
                kind: EntryKind::File,
                size: 1,
                mtime_ms: None,
                attributes: None,
                error: None,
            }],
        )
        .unwrap();
    let entry = store.entries(created.id).unwrap().remove(0);
    store
        .set_entry_status(entry.id, EntryStatus::Error, Some("boom <x>"))
        .unwrap();
    (
        store.task(created.id).unwrap(),
        store.entries(created.id).unwrap(),
    )
}

#[test]
fn csv_escapes_quotes_and_headers() {
    let (task, entries) = setup();
    let csv = render_report(&task, &entries, ReportFormat::Csv, false);
    assert!(csv.starts_with("status,path,size"));
    assert!(csv.contains("src/a.txt"));
    assert!(csv.contains("boom <x>"));
}

#[test]
fn html_escapes_user_text() {
    let (task, entries) = setup();
    let html = render_report(&task, &entries, ReportFormat::Html, false);
    assert!(html.contains("&lt;x&gt;"));
    assert!(!html.contains("boom <x>"));
}

#[test]
fn csv_escapes_delimiters() {
    let (task, mut entries) = setup();
    entries[0].error_message = Some("a,\"b\"\nline".to_string());
    let csv = render_report(&task, &entries, ReportFormat::Csv, false);
    assert!(csv.contains("\"a,\"\"b\"\"\nline\""));
}

#[test]
fn only_failed_filters_successes() {
    let (task, mut entries) = setup();
    entries[0].status = EntryStatus::Copied;
    let csv = render_report(&task, &entries, ReportFormat::Csv, true);
    assert!(!csv.contains("src/a.txt"));
    let txt = render_report(&task, &entries, ReportFormat::Txt, false);
    assert!(txt.contains("src/a.txt"));
}
