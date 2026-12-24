//! How the crate's state changes. Everything here is plain state that asks for
//! what it needs; [`drive`] is the one place that asks the server and starts a
//! timer, so the rules run in a test with neither.

use std::time::Duration;

use rune::Tx;
use serde_json::Value;
use ui_base::store::time::now_millis;
use ui_base::{App, Prefs, Reply};

use crate::Issues;

type Tell = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;
pub(crate) type Then<T> = Box<dyn FnOnce(&mut Flow, T) + Send>;

/// Something only the app can do.
pub(crate) enum Ask {
    Call {
        cmd: &'static str,
        args: Value,
        land: Then<Reply>,
    },
    Wait {
        ms: u64,
        then: Then<()>,
    },
    /// Hands an answer to whoever outside asked for it.
    Tell(Tell),
}

/// The state, and what a change to it may read and write.
pub(crate) struct Flow<'a> {
    pub data: &'a mut Issues,
    pub prefs: &'a mut Prefs,
    /// Unix milliseconds.
    pub now: i64,
}

impl Flow<'_> {
    pub fn call(&mut self, cmd: &'static str, args: Value, land: impl FnOnce(&mut Flow, Reply) + Send + 'static) {
        self.data.asks.push(Ask::Call {
            cmd,
            args,
            land: Box::new(land),
        });
    }

    pub fn wait(&mut self, ms: u64, then: impl FnOnce(&mut Flow) + Send + 'static) {
        self.data.asks.push(Ask::Wait {
            ms,
            then: Box::new(|flow, ()| then(flow)),
        });
    }

    pub fn tell(&mut self, f: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        self.data.asks.push(Ask::Tell(Box::new(f)));
    }
}

/// Makes a change, lets every view on screen catch up with it, then sends what
/// they asked for.
pub(crate) fn drive<R>(app: &mut App, change: impl FnOnce(&mut Flow) -> R) -> R {
    let now = if app.handle().is_some() { now_millis() } else { app.now };
    let mut prefs = std::mem::take(&mut app.prefs);
    let data = app.part_mut::<Issues>();
    let mut flow = Flow {
        data,
        prefs: &mut prefs,
        now,
    };
    let out = change(&mut flow);
    flow.settle();
    let asks = std::mem::take(&mut flow.data.asks);
    app.prefs = prefs;
    for ask in asks {
        perform(app, ask);
    }
    out
}

/// A snapshot has nothing to wait for, so what waits longer than typing does never runs there.
const LONGEST_IN_A_SNAPSHOT: u64 = 1_000;

fn perform(app: &mut App, ask: Ask) {
    match (ask, app.handle()) {
        (Ask::Call { cmd, args, land }, _) => app.call(cmd, args, move |app, reply, _| {
            drive(app, |flow| land(flow, reply));
        }),
        (Ask::Wait { ms, then }, Some(handle)) => {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                handle.update(move |app, _| drive(app, |flow| then(flow, ())));
            });
        }
        (Ask::Wait { ms, then }, None) if ms < LONGEST_IN_A_SNAPSHOT => drive(app, |flow| then(flow, ())),
        (Ask::Wait { .. }, None) => {}
        (Ask::Tell(tell), Some(handle)) => handle.update(tell),
        (Ask::Tell(tell), None) => tell(app, &mut Tx::default()),
    }
}
