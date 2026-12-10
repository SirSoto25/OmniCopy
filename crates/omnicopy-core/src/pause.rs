use std::sync::{Arc, Condvar, Mutex};

#[derive(Debug, Clone)]
pub struct PauseGate {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl Default for PauseGate {
    fn default() -> Self {
        Self {
            inner: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }
}

impl PauseGate {
    pub fn pause(&self) {
        let (lock, _) = &*self.inner;
        *lock.lock().unwrap() = true;
    }

    pub fn resume(&self) {
        let (lock, condvar) = &*self.inner;
        *lock.lock().unwrap() = false;
        condvar.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        let (lock, _) = &*self.inner;
        *lock.lock().unwrap()
    }

    pub fn wait_until_resumed(&self) {
        let (lock, condvar) = &*self.inner;
        let mut paused = lock.lock().unwrap();
        while *paused {
            paused = condvar.wait(paused).unwrap();
        }
    }
}
