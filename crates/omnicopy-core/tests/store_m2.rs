use omnicopy_core::model::*;
use omnicopy_core::store::{Store, StoreError};
use std::path::PathBuf;
use tempfile::tempdir;

fn task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec![PathBuf::from("/src")],
        targets: vec![PathBuf::from("/dst")],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

fn draft(name: &str) -> EntryDraft {
    EntryDraft {
        source_root: PathBuf::from("/src"),
        source_path: PathBuf::from("/src").join(name),
        relative_path: PathBuf::from("src").join(name),
        kind: EntryKind::File,
        size: 1,
        mtime_ms: None,
        attributes: None,
        error: None,
    }
}

#[test]
fn preferences_default_and_round_trip() {
    let mut store = Store::open_in_memory().unwrap();
    let defaults = store.preferences().unwrap();
    assert!(defaults.verify_after_copy);
    assert_eq!(defaults.threads, 4);
    assert_eq!(defaults.algorithm, HashAlgorithm::Sha256);
    assert_eq!(defaults.history_days, 7);

    let custom = Preferences {
        verify_after_copy: false,
        threads: 8,
        algorithm: HashAlgorithm::Blake3,
        history_days: 0,
        collision_policy: ConflictPolicy::Skip,
        on_finish: OnFinish::KeepOpen,
        ui_theme: UiTheme::System,
    };
    store.set_preferences(&custom).unwrap();
    assert_eq!(store.preferences().unwrap(), custom);
}

#[test]
fn purge_history_removes_only_expired_terminal_tasks() {
    let mut store = Store::open_in_memory().unwrap();
    let old = store.create_task(&task()).unwrap().id;
    let active = store.create_task(&task()).unwrap().id;
    store.set_task_state(old, TaskState::Done).unwrap();
    store.set_history_expiry(old, Some(1_000)).unwrap();
    store.set_task_state(active, TaskState::Queued).unwrap();
    store.set_history_expiry(active, Some(1_000)).unwrap();

    assert_eq!(store.purge_history(2_000).unwrap(), 1);
    assert!(store.task(old).is_err());
    assert!(store.task(active).is_ok());
}

#[test]
fn clear_history_keeps_non_terminal_tasks() {
    let mut store = Store::open_in_memory().unwrap();
    let done = store.create_task(&task()).unwrap().id;
    let queued = store.create_task(&task()).unwrap().id;
    store.set_task_state(done, TaskState::Done).unwrap();
    store.set_task_state(queued, TaskState::Queued).unwrap();

    assert_eq!(store.clear_history().unwrap(), 1);
    assert!(store.task(done).is_err());
    assert!(store.task(queued).is_ok());
}

#[test]
fn all_and_queued_tasks_are_ordered_by_creation() {
    let mut store = Store::open_in_memory().unwrap();
    let first = store.create_task(&task()).unwrap().id;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = store.create_task(&task()).unwrap().id;
    std::thread::sleep(std::time::Duration::from_millis(2));
    let third = store.create_task(&task()).unwrap().id;
    store.set_task_state(first, TaskState::Done).unwrap();
    store.set_task_state(second, TaskState::Queued).unwrap();
    store.set_task_state(third, TaskState::Queued).unwrap();

    let all: Vec<_> = store
        .all_tasks()
        .unwrap()
        .into_iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(all, vec![third, second, first]);
    let queued: Vec<_> = store
        .queued_tasks()
        .unwrap()
        .into_iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(queued, vec![second, third]);
}

#[test]
fn second_store_on_the_same_file_is_refused() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("db.sqlite");
    let first = Store::open(&path).unwrap();
    match Store::open(&path) {
        Err(StoreError::Locked) => {}
        Err(error) => panic!("second open returned {error}"),
        Ok(_) => panic!("second open unexpectedly succeeded"),
    }
    drop(first);
    assert!(Store::open(&path).is_ok());
}

#[test]
fn paused_tasks_are_reported_for_queue_gating() {
    let mut store = Store::open_in_memory().unwrap();
    let id = store.create_task(&task()).unwrap().id;
    assert!(!store.has_paused_tasks().unwrap());
    store.set_task_state(id, TaskState::Paused).unwrap();
    assert!(store.has_paused_tasks().unwrap());
    store.set_task_state(id, TaskState::Queued).unwrap();
    assert!(!store.has_paused_tasks().unwrap());
}

#[test]
fn retry_failed_only_resets_failed_rows() {
    let mut store = Store::open_in_memory().unwrap();
    let created = store.create_task(&task()).unwrap();
    let entries = vec![draft("a.txt"), draft("b.txt")];
    store
        .insert_entries(created.id, &created.targets, &entries)
        .unwrap();
    let loaded = store.entries(created.id).unwrap();
    store
        .set_entry_status(loaded[0].id, EntryStatus::Copied, None)
        .unwrap();
    store
        .set_entry_status(loaded[1].id, EntryStatus::Error, Some("boom"))
        .unwrap();

    assert_eq!(store.retry_failed(created.id).unwrap(), 1);
    let reloaded = store.entries(created.id).unwrap();
    assert_eq!(reloaded[0].status, EntryStatus::Copied);
    assert_eq!(reloaded[1].status, EntryStatus::Pending);
    assert!(reloaded[1].error_message.is_none());
}

#[test]
fn history_survives_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("db.sqlite");
    let prefs = Preferences {
        verify_after_copy: false,
        threads: 2,
        algorithm: HashAlgorithm::Md5,
        history_days: 1,
        collision_policy: ConflictPolicy::Skip,
        on_finish: OnFinish::KeepOpen,
        ui_theme: UiTheme::System,
    };
    {
        let mut store = Store::open(&path).unwrap();
        store.set_preferences(&prefs).unwrap();
        let id = store.create_task(&task()).unwrap().id;
        store.set_task_state(id, TaskState::Done).unwrap();
        store.set_history_expiry(id, Some(4_000)).unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.preferences().unwrap(), prefs);
    assert_eq!(store.purge_history(3_000).unwrap(), 0);
    assert_eq!(store.purge_history(5_000).unwrap(), 1);
}
