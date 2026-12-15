//! Pause and cancel for the installation (INSTALLER, and the updates JOUER applies).
//! Downloads wait at checkpoints while paused; cancelling stops the downloads and the NeoForge installer.
//! Files already downloaded are kept, so the next INSTALLER continues where it stopped.
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex};

pub const CANCELLED: &str = "Installation annulée.";

#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(CANCELLED)
    }
}
impl std::error::Error for Cancelled {}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub active: bool,
    pub paused: bool,
    pub cancelled: bool,
}

struct Inner {
    state: State,
    children: Vec<Arc<Mutex<Child>>>,
}

static INNER: Mutex<Inner> = Mutex::new(Inner { state: State { active: false, paused: false, cancelled: false }, children: Vec::new() });
static WAKE: Condvar = Condvar::new();

fn lock() -> std::sync::MutexGuard<'static, Inner> {
    INNER.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn state() -> State {
    lock().state
}

/// A new installation starts: not paused, not cancelled.
pub fn begin() {
    lock().state = State { active: true, paused: false, cancelled: false };
}

pub fn end() {
    let mut g = lock();
    g.state.active = false;
    g.state.paused = false;
    g.children.clear();
    WAKE.notify_all();
}

pub fn pause() {
    let mut g = lock();
    if g.state.active && !g.state.cancelled {
        g.state.paused = true;
    }
}

pub fn resume() {
    lock().state.paused = false;
    WAKE.notify_all();
}

pub fn cancel() {
    let mut g = lock();
    if !g.state.active {
        return;
    }
    g.state.cancelled = true;
    g.state.paused = false;
    for child in g.children.drain(..) {
        if let Ok(mut c) = child.lock() {
            let _ = c.kill();
        }
    }
    WAKE.notify_all();
}

pub fn is_cancelled() -> bool {
    lock().state.cancelled
}

/// Waits while paused; fails when the installation was cancelled. Returns true when it actually waited.
pub fn checkpoint() -> Result<bool, Cancelled> {
    let mut g = lock();
    let mut waited = false;
    while g.state.paused && !g.state.cancelled {
        waited = true;
        g = WAKE.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    if g.state.cancelled { Err(Cancelled) } else { Ok(waited) }
}

/// A program (NeoForge installer) that must be stopped if the installation is cancelled.
pub fn track(child: Child) -> Arc<Mutex<Child>> {
    let child = Arc::new(Mutex::new(child));
    let mut g = lock();
    if g.state.cancelled {
        if let Ok(mut c) = child.lock() {
            let _ = c.kill();
        }
    }
    g.children.push(child.clone());
    child
}

/// Waits for a tracked program without holding its lock, so cancel() can kill it meanwhile.
pub fn wait(child: &Arc<Mutex<Child>>) -> std::io::Result<std::process::ExitStatus> {
    loop {
        // The child's lock must be released before INNER is taken: cancel() takes INNER, then each child's lock.
        let finished = child.lock().unwrap_or_else(|e| e.into_inner()).try_wait()?;
        if let Some(status) = finished {
            lock().children.retain(|c| !Arc::ptr_eq(c, child));
            return Ok(status);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Tests that use the global pause/cancel state hold this so they don't see each other's cancel.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());
