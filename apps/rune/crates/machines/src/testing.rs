//! A host whose calls a test answers by hand.

use std::collections::VecDeque;
use std::time::Duration;

use dray_core::servers::LOCAL;
use serde_json::{Value, json};
use ui_wire::{Reply, Wire};

use crate::fixture::server_json;
use crate::{Host, Machines, heard};

pub struct Sent {
    pub server: String,
    pub cmd: String,
    pub args: Value,
}

type Land = Box<dyn FnOnce(&mut Fake, Reply)>;
type Then = Box<dyn FnOnce(&mut Fake)>;

pub struct Fake {
    pub machines: Machines,
    pub wire: Wire,
    pub sent: Vec<Sent>,
    /// Keeps calls out until [`Fake::land_next`], rather than answering at once.
    pub slow: bool,
    /// What the next calls answer, oldest first. Null after that.
    pub replies: VecDeque<Reply>,
    pub out: VecDeque<Land>,
    pub timers: Vec<(Duration, Then)>,
    pub heard: Vec<(String, String, Value)>,
    pub opened: Vec<String>,
    /// Why nothing opens, where nothing does.
    pub no_browser: Option<&'static str>,
    pub remembered: Vec<(String, Value)>,
}

impl Default for Fake {
    fn default() -> Fake {
        Fake {
            machines: Machines::default(),
            wire: Wire::fixture(Default::default()),
            sent: Vec::new(),
            slow: false,
            replies: VecDeque::new(),
            out: VecDeque::new(),
            timers: Vec::new(),
            heard: Vec::new(),
            opened: Vec::new(),
            no_browser: None,
            remembered: Vec::new(),
        }
    }
}

impl Fake {
    pub fn take_sent(&mut self) -> Vec<Sent> {
        std::mem::take(&mut self.sent)
    }

    /// The commands sent since last asked, as `server cmd`.
    pub fn commands(&mut self) -> Vec<String> {
        let sent = self.take_sent().into_iter();
        sent.map(|c| format!("{} {}", c.server, c.cmd)).collect()
    }

    pub fn land_next(&mut self, reply: Reply) {
        let land = self.out.pop_front().expect("a call out");
        land(self, reply);
    }

    pub fn tick(&mut self) {
        for (_, then) in std::mem::take(&mut self.timers) {
            then(self);
        }
    }
}

impl Host for Fake {
    fn machines(&mut self) -> &mut Machines {
        &mut self.machines
    }

    fn wire(&self) -> &Wire {
        &self.wire
    }

    fn call_on(
        &mut self,
        server: Option<&str>,
        cmd: &str,
        args: Value,
        land: impl FnOnce(&mut Self, Reply) + Send + 'static,
    ) {
        let session = args["sessionId"].as_str().unwrap_or_default();
        let server = server.map_or_else(|| self.wire.server_of_session(session), str::to_string);
        self.sent.push(Sent {
            server,
            cmd: cmd.into(),
            args,
        });
        if self.slow {
            self.out.push_back(Box::new(land));
        } else {
            let reply = self.replies.pop_front().unwrap_or(Ok(Value::Null));
            land(self, reply);
        }
    }

    fn after(&mut self, wait: Duration, then: impl FnOnce(&mut Self) + Send + 'static) {
        self.timers.push((wait, Box::new(then)));
    }

    fn hear(&mut self, server: &str, name: &str, mut payload: Value) {
        heard(self, server, name, &mut payload);
        self.heard.push((server.into(), name.into(), payload));
    }

    fn open_url(&mut self, url: &str, failed: impl FnOnce(&mut Self, String) + Send + 'static) {
        self.opened.push(url.into());
        if let Some(why) = self.no_browser {
            failed(self, why.into());
        }
    }

    fn wake(&mut self, server: &str, done: impl FnOnce(&mut Self, Result<(), String>) + Send + 'static) {
        self.call_on(Some(LOCAL), "resume_boat", json!({ "id": server }), |app, woken| {
            done(app, woken.map(drop).map_err(|e| ui_wire::error_text(&e)))
        });
    }

    fn remember(&mut self, key: &str, value: Value) {
        self.remembered.push((key.into(), value));
    }
}

/// `id` as the only remote, connected or not.
pub fn up(app: &mut Fake, id: &str, connected: bool) {
    let status = if connected { "connected" } else { "disconnected" };
    app.hear(
        LOCAL,
        "servers_changed",
        json!([server_json(id, json!({ "status": status }))]),
    );
}

/// An index entry, as [`dray_core::store::SessionIndexItem`] reads one.
pub fn row(id: &str, more: Value) -> dray_core::store::SessionIndexItem {
    let mut item = json!({
        "sessionId": id, "harness": "claude_code", "cwd": "/repo", "projectPath": "/repo", "branch": null,
        "worktreeName": null, "title": id, "model": "haiku", "created": "2026-11-10T00:00:00Z",
        "modified": "2026-11-10T00:00:00Z", "archived": false, "pinned": false,
    });
    if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
        item.extend(more);
    }
    serde_json::from_value(item).expect("an index entry")
}
