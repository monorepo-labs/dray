//! Which bots here are being moved to another server (#2491), and what that
//! stops: no message is taken and no routine runs, so nothing lands on a bot
//! after it was packed. In memory on purpose: a restart undoes the move, and
//! [`super::transfer`] writes the one step that can't be undone.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use super::{same_dir, Bot};

/// How long a move stands without the app moving it saying it still is, so one
/// that quit and never came back leaves the bot usable.
const LEASE: Duration = Duration::from_secs(5 * 60);

struct Moving {
    id: String,
    bot: String,
    name: String,
    path: String,
    /// `None` once the bot is given up: it is never this server's again.
    until: Option<Instant>,
    /// What was packed, to tell whether it is still what is here.
    print: Option<u64>,
}

impl Moving {
    fn stands(&self) -> bool {
        self.until.is_none_or(|until| Instant::now() < until)
    }
}

#[derive(Default)]
struct State {
    moves: Vec<Moving>,
    /// Sends under way, by the folder they run in.
    sends: HashMap<String, usize>,
    /// Reports waiting for a move to end, by the bot's folder.
    waiting: HashMap<String, usize>,
}

impl State {
    fn at(&mut self, path: &str) -> Option<&Moving> {
        self.moves.retain(Moving::stands);
        self.moves.iter().find(|m| same_dir(&m.path, path))
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

fn key(path: &str) -> String {
    path.trim_end_matches('/').to_string()
}

fn less(counts: &mut HashMap<String, usize>, key: &str) {
    if let Some(n) = counts.get_mut(key) {
        *n -= 1;
        if *n == 0 {
            counts.remove(key);
        }
    }
}

/// A send into a folder, counted until dropped.
pub(crate) struct Entered(String);

impl Drop for Entered {
    fn drop(&mut self) {
        less(&mut STATE.lock().unwrap().sends, &self.0);
    }
}

/// Counts a send into `cwd`, or refuses it where that is a moving bot's folder.
pub(crate) fn enter(cwd: &str) -> Result<Entered> {
    let mut state = STATE.lock().unwrap();
    if let Some(moving) = state.at(cwd) {
        bail!("{} is moving to another machine, so the message wasn't sent.", moving.name);
    }
    *state.sends.entry(key(cwd)).or_default() += 1;
    Ok(Entered(key(cwd)))
}

/// Starts move `id` of `bot`. Refused where a send is already on its way in: it
/// counts itself first, so the caller's look for a running turn misses none.
pub(crate) fn freeze(id: &str, bot: &Bot) -> Result<()> {
    let mut state = STATE.lock().unwrap();
    if state.at(&bot.path).is_some() {
        bail!("{} is already moving.", bot.name);
    }
    if state.sends.contains_key(&key(&bot.path)) {
        bail!(super::transfer::mid_reply(&bot.name));
    }
    state.moves.push(Moving {
        id: id.into(),
        bot: bot.id.clone(),
        name: bot.name.clone(),
        path: bot.path.clone(),
        until: Some(Instant::now() + LEASE),
        print: None,
    });
    Ok(())
}

/// Notes what move `id` packed.
pub(crate) fn packed(id: &str, print: u64) {
    if let Some(m) = STATE.lock().unwrap().moves.iter_mut().find(|m| m.id == id) {
        m.print = Some(print);
    }
}

/// Keeps move `id` standing. False where it no longer does.
pub(crate) fn renew(id: &str) -> bool {
    let mut state = STATE.lock().unwrap();
    let Some(m) = state.moves.iter_mut().find(|m| m.id == id && m.stands()) else { return false };
    m.until = m.until.map(|_| Instant::now() + LEASE);
    true
}

/// Move `id`'s bot and what it packed, no longer lapsing: the bot is about to
/// be given up. `None` where the move ended, so the bot may have moved on.
pub(crate) fn claim(id: &str) -> Option<(String, Option<u64>)> {
    let mut state = STATE.lock().unwrap();
    let m = state.moves.iter_mut().find(|m| m.id == id && m.stands())?;
    m.until = None;
    Some((m.bot.clone(), m.print))
}

/// Stops `bot` for good, for a move a restart cut off after it was given up.
pub(crate) fn given_up(id: &str, bot: &Bot) {
    let mut state = STATE.lock().unwrap();
    state.moves.retain(|m| m.id != id);
    state.moves.push(Moving {
        id: id.into(),
        bot: bot.id.clone(),
        name: bot.name.clone(),
        path: bot.path.clone(),
        until: None,
        print: None,
    });
}

/// Ends move `id`: whatever bot is still here answers again.
pub(crate) fn thaw(id: &str) {
    STATE.lock().unwrap().moves.retain(|m| m.id != id);
}

/// Whether bot `id` is being moved, so its routines wait.
pub(crate) fn is_moving(id: &str) -> bool {
    STATE.lock().unwrap().moves.iter().any(|m| m.bot == id && m.stands())
}

/// Reports waiting for the bot at `path` to stop moving.
pub(crate) fn waiting(path: &str) -> bool {
    STATE.lock().unwrap().waiting.contains_key(&key(path))
}

/// Holds something Dray sends the bot at `cwd` itself until it stops moving.
pub(crate) async fn wait_out(cwd: &str) {
    while STATE.lock().unwrap().at(cwd).is_some() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// [`wait_out`] for a report, which keeps the bot here to hear it: nobody is
/// there to send a refused one again.
pub(crate) async fn hold_report(cwd: &str) {
    struct Waiting(String);
    impl Drop for Waiting {
        fn drop(&mut self) {
            less(&mut STATE.lock().unwrap().waiting, &self.0);
        }
    }
    let _waiting = {
        let mut state = STATE.lock().unwrap();
        if state.at(cwd).is_none() {
            return;
        }
        *state.waiting.entry(key(cwd)).or_default() += 1;
        Waiting(key(cwd))
    };
    wait_out(cwd).await;
}
