//! Looking again for an agent that was missing (`useAgentAvailability.ts`): the
//! reader may just have installed it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ui_base::{App, json};

use crate::State;

/// Each look costs the server a login shell per missing agent, so a focus
/// flicking between windows asks at most this often.
const GAP: Duration = Duration::from_secs(15);

pub type Rechecked = HashMap<String, Instant>;

/// Has `server` look for every agent it reads as missing, then asks again.
pub fn missing(app: &mut App, server: &str) {
    let agents = app.store.agents_on(server).unwrap_or_default().iter();
    let gone: Vec<_> = agents.filter(|a| !a.available).map(|a| a.harness).collect();
    let last = &mut app.part_mut::<State>().rechecked;
    if gone.is_empty() || last.get(server).is_some_and(|at| at.elapsed() < GAP) {
        return;
    }
    last.insert(server.into(), Instant::now());
    let waits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(gone.len()));
    for harness in gone {
        let (waits, server) = (waits.clone(), server.to_string());
        let to = server.clone();
        app.call_to(
            Some(&to),
            "recheck_agent",
            json!({ "harness": harness }),
            move |app, _, _| {
                if waits.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) == 1 {
                    app.chats(|store| store.read_agents(&server));
                }
            },
        );
    }
}

/// [`missing`] on every server that has answered.
pub fn everywhere(app: &mut App) {
    let servers: Vec<_> = app.store.agent_servers().map(String::from).collect();
    servers.iter().for_each(|s| missing(app, s));
}
