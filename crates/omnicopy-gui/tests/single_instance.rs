use omnicopy_gui::single_instance::{InstanceLock, LockError};
use tempfile::tempdir;

#[test]
fn a_second_lock_on_the_same_file_is_refused() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("omnicopy.lock");
    let first = InstanceLock::acquire(&path).unwrap();
    assert!(matches!(
        InstanceLock::acquire(&path),
        Err(LockError::AlreadyRunning)
    ));
    drop(first);
    assert!(InstanceLock::acquire(&path).is_ok());
}
