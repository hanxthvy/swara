//! Sinyal bangun lintas thread untuk jendela. Tidak ada polling saat idle.
use std::sync::{Condvar, Mutex};
use std::time::Duration;

struct State {
    pending: bool,
}

static STATUS: Mutex<State> = Mutex::new(State { pending: false });
static BELL: Condvar = Condvar::new();

pub fn wake() {
    if let Ok(mut g) = STATUS.lock() {
        g.pending = true;
        BELL.notify_all();
    }
}

pub fn wait(limit: Duration) {
    let Ok(mut g) = STATUS.lock() else { return };
    if g.pending {
        g.pending = false;
        return;
    }
    if let Ok((mut g, _)) = BELL.wait_timeout(g, limit) {
        g.pending = false;
    }
}
