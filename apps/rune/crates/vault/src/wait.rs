//! `lib/vaultWait.ts`: a server's wait after too many wrong passphrases,
//! counted down here on both of this machine's clocks.

use std::time::{Duration, Instant, SystemTime};

use ui_base::App;

use crate::State;

/// The further along of the two clocks wins, so one set back never holds the
/// button off past the wait, nor one that stops while the machine sleeps.
#[derive(Clone, Copy)]
pub(crate) struct Wait {
    pub ms: u64,
    pub wall: SystemTime,
    pub steady: Instant,
}

impl Wait {
    pub fn start(ms: u64) -> Wait {
        Wait {
            ms,
            wall: SystemTime::now(),
            steady: Instant::now(),
        }
    }

    /// Milliseconds left of it.
    pub fn left(&self, wall: SystemTime, steady: Instant) -> u64 {
        let wall = wall.duration_since(self.wall).unwrap_or_default();
        let gone = wall.max(steady.saturating_duration_since(self.steady));
        self.ms.saturating_sub(gone.as_millis() as u64)
    }
}

/// Milliseconds until `server`'s vault takes a passphrase again, redrawn each
/// second; 0 where it takes one now.
pub fn vault_wait(app: &App, server: &str) -> u64 {
    let wait = app.part::<State>().and_then(|s| s.waits.get(server));
    wait.map_or(0, |w| w.left(SystemTime::now(), Instant::now()))
}

/// Whether `error` is `server` refusing every passphrase for now, whose wait is
/// then counted down here. False leaves the words to the caller.
pub fn note_wait(app: &mut App, server: &str, error: &str) -> bool {
    let Some(said) = wait_said(error) else { return false };
    // The server's own status is to the millisecond, its words to the minute.
    if vault_wait(app, server) == 0 {
        set(app, server, Some(said));
    }
    true
}

/// The server's own words for it, so the line it sent and the one counting down
/// read the same.
pub fn too_many_tries(ms: u64) -> String {
    let secs = ms.div_ceil(1000).max(1);
    let left = match secs {
        ..60 => format!("{secs} sec"),
        _ => format!("{} min", secs.div_ceil(60)),
    };
    format!("Too many tries. Try again in {left}.")
}

/// The wait a refusal names, in milliseconds.
pub(crate) fn wait_said(error: &str) -> Option<u64> {
    let (_, rest) = error.split_once("Too many tries. Try again in ")?;
    let (n, unit) = rest.split_once(' ')?;
    let each = match unit {
        u if u.starts_with("sec.") => 1000,
        u if u.starts_with("min.") => 60_000,
        _ => return None,
    };
    Some(n.parse::<u64>().ok()? * each)
}

/// Starts `server`'s wait, or ends it.
pub(crate) fn set(app: &mut App, server: &str, ms: Option<u64>) {
    let state = app.part_mut::<State>();
    match ms.filter(|ms| *ms > 0) {
        Some(ms) => drop(state.waits.insert(server.into(), Wait::start(ms))),
        None => drop(state.waits.remove(server)),
    }
    count_down(app);
}

/// Draws the line again each second while any vault waits.
fn count_down(app: &mut App) {
    let left = |w: &Wait| w.left(SystemTime::now(), Instant::now()) > 0;
    let state = app.part_mut::<State>();
    if state.counting || !state.waits.values().any(left) {
        return;
    }
    state.counting = true;
    app.after(Duration::from_secs(1), |app, _| {
        app.part_mut::<State>().counting = false;
        count_down(app);
    });
}
