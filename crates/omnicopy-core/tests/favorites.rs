use omnicopy_core::engine::{EngineEvent, spawn};
use omnicopy_core::platform::SystemPlatform;
use omnicopy_core::store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn wait_targets(engine: &omnicopy_core::engine::EngineHandle) -> (Vec<PathBuf>, Vec<PathBuf>) {
    for _ in 0..10 {
        if let Some(EngineEvent::Targets { favorites, recents }) =
            engine.next_event(Duration::from_millis(200))
        {
            return (favorites, recents);
        }
    }
    panic!("no Targets event");
}

#[test]
fn favorites_round_trip_through_the_engine() {
    let dir = tempdir().unwrap();
    let engine = spawn(
        Store::open(&dir.path().join("db.sqlite")).unwrap(),
        Arc::new(SystemPlatform),
    )
    .unwrap();
    engine.add_favorite("/backup/photos".into()).unwrap();
    let (favorites, _) = wait_targets(&engine);
    assert_eq!(favorites, vec![PathBuf::from("/backup/photos")]);
    engine.remove_favorite("/backup/photos".into()).unwrap();
    let (favorites, _) = wait_targets(&engine);
    assert!(favorites.is_empty());
}

#[test]
fn favorites_are_sorted_newest_first_and_limited() {
    let dir = tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("db.sqlite")).unwrap();
    store.add_favorite(std::path::Path::new("/a"), 1).unwrap();
    store.add_favorite(std::path::Path::new("/b"), 2).unwrap();
    assert_eq!(
        store.favorites().unwrap(),
        vec![PathBuf::from("/b"), PathBuf::from("/a")]
    );
    for index in 0..25 {
        store
            .remember_recent(PathBuf::from(format!("/r{index}")), index)
            .unwrap();
    }
    let recents = store.recents().unwrap();
    assert_eq!(recents.len(), 20);
    assert_eq!(recents[0], PathBuf::from("/r24"));
}

#[test]
fn removed_favorites_disappear_from_the_engine_list() {
    let dir = tempdir().unwrap();
    let engine = spawn(
        Store::open(&dir.path().join("db.sqlite")).unwrap(),
        Arc::new(SystemPlatform),
    )
    .unwrap();
    engine.add_favorite("/one".into()).unwrap();
    let (first, _) = wait_targets(&engine);
    assert_eq!(first.len(), 1);
    engine.add_favorite("/two".into()).unwrap();
    let (favorites, _) = wait_targets(&engine);
    assert_eq!(favorites.len(), 2);
    engine.remove_favorite("/one".into()).unwrap();
    let (favorites, _) = wait_targets(&engine);
    assert_eq!(favorites, vec![PathBuf::from("/two")]);
}
