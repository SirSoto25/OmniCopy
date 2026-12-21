use omnicopy_core::engine::{EngineEvent, spawn};
use omnicopy_core::model::*;
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn task() -> NewTask {
    NewTask {
        kind: TaskKind::Copy,
        sources: vec!["/src".into()],
        targets: vec!["/dst".into()],
        options: CopyOptions::default(),
        path_mode: PathMode::AppendName,
    }
}

#[test]
fn task_list_and_selection_are_emitted() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("db.sqlite")).unwrap();
    let id = store.create_task(&task()).unwrap().id;
    store.set_task_state(id, TaskState::Done).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.recover().unwrap();

    let mut saw_list = false;
    while let Some(event) = engine.next_event(Duration::from_millis(200)) {
        if let EngineEvent::TaskList { tasks } = event {
            assert_eq!(tasks.len(), 1);
            saw_list = true;
            break;
        }
    }
    assert!(saw_list);

    engine.load_task(id).unwrap();
    let mut saw_selected = false;
    let mut saw_entries = false;
    for _ in 0..10 {
        match engine.next_event(Duration::from_millis(200)) {
            Some(EngineEvent::TaskSelected { task_id }) => {
                assert_eq!(task_id, id);
                saw_selected = true;
            }
            Some(EngineEvent::EntriesLoaded { task_id, .. }) => {
                assert_eq!(task_id, id);
                saw_entries = true;
            }
            Some(_) => {}
            None => break,
        }
        if saw_selected && saw_entries {
            break;
        }
    }
    assert!(saw_selected && saw_entries);
}

#[test]
fn deleting_a_done_task_removes_it_and_emits_a_new_list() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("db.sqlite")).unwrap();
    let id = store.create_task(&task()).unwrap().id;
    store.set_task_state(id, TaskState::Done).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.delete_task(id).unwrap();

    let mut saw_empty = false;
    for _ in 0..10 {
        match engine.next_event(Duration::from_millis(200)) {
            Some(EngineEvent::TaskList { tasks }) if tasks.is_empty() => {
                saw_empty = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(saw_empty);
}

#[test]
fn preferences_are_loaded_and_saved() {
    let dir = tempdir().unwrap();
    let store = Store::open(&dir.path().join("db.sqlite")).unwrap();
    let engine = spawn(store, Arc::new(SystemPlatform)).unwrap();
    engine.load_preferences().unwrap();
    let mut loaded = None;
    for _ in 0..10 {
        if let Some(EngineEvent::PreferencesChanged { preferences }) =
            engine.next_event(Duration::from_millis(200))
        {
            loaded = Some(preferences);
            break;
        }
    }
    let loaded = loaded.expect("preferences event");
    assert!(loaded.verify_after_copy);

    engine
        .set_preferences(Preferences {
            verify_after_copy: false,
            threads: 2,
            algorithm: HashAlgorithm::Blake3,
            history_days: 1,
            collision_policy: ConflictPolicy::Skip,
            on_finish: OnFinish::KeepOpen,
            ui_theme: UiTheme::System,
        })
        .unwrap();
    let mut saved = None;
    for _ in 0..10 {
        if let Some(EngineEvent::PreferencesChanged { preferences }) =
            engine.next_event(Duration::from_millis(200))
        {
            saved = Some(preferences);
            break;
        }
    }
    let saved = saved.expect("saved preferences");
    assert!(!saved.verify_after_copy);
    assert_eq!(saved.threads, 2);
    assert_eq!(saved.algorithm, HashAlgorithm::Blake3);
}
