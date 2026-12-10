use omnicopy_core::model::*;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use tempfile::tempdir;

fn draft(rel: &str) -> EntryDraft {
    EntryDraft {
        source_root: PathBuf::from("/src"),
        source_path: PathBuf::from("/src").join(rel),
        relative_path: PathBuf::from("src").join(rel),
        kind: EntryKind::File,
        size: 11,
        mtime_ms: Some(1_700_000_000_000),
        attributes: None,
        error: None,
    }
}

fn new_task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![PathBuf::from("/src")],
        targets: vec![PathBuf::from("/dst")],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn task_and_entries_round_trip() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store
        .insert_entries(created.id, &created.targets, &[draft("a.txt")])
        .unwrap();

    let task = store.task(created.id).unwrap();
    assert_eq!(task.state, TaskState::Queued);
    assert_eq!(task.targets, vec![PathBuf::from("/dst")]);
    assert_eq!(task.path_mode, PathMode::AppendName);

    let entries = store.entries(created.id).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].relative_path, PathBuf::from("src/a.txt"));
    assert_eq!(entries[0].status, EntryStatus::Pending);
    assert_eq!(
        entries[0].targets[0].dest_path,
        PathBuf::from("/dst/src/a.txt")
    );
    assert_eq!(entries[0].targets[0].status, EntryStatus::Pending);
}

#[test]
fn state_changes_are_persisted() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store
        .insert_entries(created.id, &created.targets, &[draft("a.txt")])
        .unwrap();
    let entry = store.entries(created.id).unwrap().remove(0);

    store
        .set_task_state(created.id, TaskState::Running)
        .unwrap();
    store.set_task_error(created.id, Some("boom")).unwrap();
    store
        .set_entry_status(entry.id, EntryStatus::Copied, None)
        .unwrap();
    store.set_entry_hash(entry.id, "abc").unwrap();
    store
        .set_target_state(
            entry.id,
            created.targets[0].id,
            EntryStatus::Copied,
            Some("abc"),
            None,
        )
        .unwrap();

    assert_eq!(store.task(created.id).unwrap().state, TaskState::Running);
    assert_eq!(
        store.task(created.id).unwrap().error.as_deref(),
        Some("boom")
    );
    let reloaded = store.entries(created.id).unwrap().remove(0);
    assert_eq!(reloaded.status, EntryStatus::Copied);
    assert_eq!(reloaded.source_hash.as_deref(), Some("abc"));
    assert_eq!(reloaded.targets[0].target_hash.as_deref(), Some("abc"));
}

#[test]
fn check_constraints_reject_invalid_states() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.sqlite");
    let mut store = Store::open(&path).unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store
        .insert_entries(created.id, &created.targets, &[draft("a.txt")])
        .unwrap();
    drop(store);

    let conn = rusqlite::Connection::open(&path).unwrap();
    assert!(
        conn.execute(
            "update tasks set state = 'nonsense' where id = ?1",
            [created.id]
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "update file_entries set status = 'nonsense' where task_id = ?1",
            [created.id]
        )
        .is_err()
    );
}

#[test]
fn deleting_a_task_cascades_to_entries_and_targets() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store
        .insert_entries(created.id, &created.targets, &[draft("a.txt")])
        .unwrap();
    store.set_task_state(created.id, TaskState::Done).unwrap();
    store.delete_task(created.id).unwrap();
    assert!(store.task(created.id).is_err());
    assert!(store.entries(created.id).unwrap().is_empty());
}

#[test]
fn recoverable_tasks_are_the_non_terminal_ones() {
    let mut store = Store::open_in_memory().unwrap();
    let a = store.create_task(&new_task()).unwrap().id;
    let b = store.create_task(&new_task()).unwrap().id;
    let c = store.create_task(&new_task()).unwrap().id;
    store.set_task_state(a, TaskState::Queued).unwrap();
    store.set_task_state(b, TaskState::Paused).unwrap();
    store.set_task_state(c, TaskState::Done).unwrap();
    let ids: Vec<_> = store
        .recoverable_tasks()
        .unwrap()
        .into_iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(ids, vec![a, b]);
}

#[test]
fn reset_writing_entries_returns_them_to_pending() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&new_task()).unwrap();
    store
        .insert_entries(created.id, &created.targets, &[draft("a.txt")])
        .unwrap();
    let entry = store.entries(created.id).unwrap().remove(0);
    store
        .set_entry_status(entry.id, EntryStatus::Writing, None)
        .unwrap();
    store
        .set_target_state(
            entry.id,
            created.targets[0].id,
            EntryStatus::Writing,
            None,
            None,
        )
        .unwrap();

    store.reset_writing(created.id).unwrap();

    let entry = store.entries(created.id).unwrap().remove(0);
    assert_eq!(entry.status, EntryStatus::Pending);
    assert_eq!(entry.targets[0].status, EntryStatus::Pending);
}

#[test]
fn data_survives_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.sqlite");
    let id = {
        let mut store = Store::open(&path).unwrap();
        let created = store.create_task(&new_task()).unwrap();
        store
            .insert_entries(created.id, &created.targets, &[draft("a.txt")])
            .unwrap();
        created.id
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.task(id).unwrap().sources, vec![PathBuf::from("/src")]);
    assert_eq!(store.entries(id).unwrap().len(), 1);
}
