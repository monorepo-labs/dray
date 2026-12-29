//! The connections with no window: prints what each server says as it comes and
//! goes. Runs on `DRAY_HOME`, so point that at a scratch server's.
//!
//!   DRAY_HOME=~/.dray-rune cargo run -p ui-machines --example live -- 30
//!   … -- 30 ws://127.0.0.1:7342 ~/.dray-rune-box/serve-token    adds a remote first

use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ui_machines::{Host, LOCAL, Machines, Net, heard, kept, start};
use ui_wire::{Reply, Signal, Wire};

type Job = Box<dyn FnOnce(&mut Cli) + Send>;

struct Cli {
    machines: Machines,
    wire: Wire,
    net: Net,
    jobs: Sender<Job>,
    began: Instant,
}

impl Cli {
    fn say(&self, line: String) {
        println!("{:6.2}s {line}", self.began.elapsed().as_secs_f32());
    }

    fn list(&mut self, server: &str) {
        let from = server.to_string();
        let args = json!({ "archived": false });
        self.call_on(
            Some(server),
            "list_session_index_items",
            args,
            move |cli, reply| match reply {
                Ok(rows) => {
                    let rows = rows.as_array().cloned().unwrap_or_default();
                    cli.say(format!("{from}: {} sessions", rows.len()));
                    for row in rows.iter().take(3) {
                        let session = row["sessionId"].as_str().unwrap_or_default();
                        let on = cli.wire.server_of_session(session);
                        cli.say(format!("  {} in {} (calls go to {on})", row["title"], row["cwd"]));
                    }
                }
                Err(e) => cli.say(format!("{from}: {e}")),
            },
        );
    }
}

impl Host for Cli {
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
        land: impl FnOnce(&mut Cli, Reply) + Send + 'static,
    ) {
        let jobs = self.jobs.clone();
        self.wire.call_to(server, cmd, args, move |reply| {
            let _ = jobs.send(Box::new(move |cli| land(cli, reply)));
        });
    }

    fn after(&mut self, wait: Duration, then: impl FnOnce(&mut Cli) + Send + 'static) {
        let jobs = self.jobs.clone();
        self.net.after(wait, move || drop(jobs.send(Box::new(then))));
    }

    fn hear(&mut self, server: &str, name: &str, mut payload: Value) {
        heard(self, server, name, &mut payload);
        match name {
            "live_state" => {
                let count = |key: &str| payload[key].as_array().map_or(0, Vec::len);
                self.say(format!(
                    "{server}: live_state, {} cards, {} task sets",
                    count("asks"),
                    count("tasks")
                ));
                self.list(server);
            }
            "local_server_changed" => self.say(format!("{LOCAL}: {} {}", payload["status"], payload["error"])),
            "servers_changed" => {
                for s in self.machines.servers.list.clone() {
                    let line = self.machines.servers.offline_line(&s.id);
                    self.say(format!(
                        "{}: {:?} {}",
                        s.name,
                        s.status,
                        line.unwrap_or("connected".into())
                    ));
                }
            }
            _ => self.say(format!("{server}: {name}")),
        }
    }

    fn open_url(&mut self, url: &str, _: impl FnOnce(&mut Cli, String) + Send + 'static) {
        self.say(format!("opens {url}"));
    }

    fn wake(&mut self, _: &str, done: impl FnOnce(&mut Self, Result<(), String>) + Send + 'static) {
        done(self, Err("nothing here is asleep".into()));
    }

    fn remember(&mut self, _: &str, _: Value) {}
}

fn main() {
    env_logger::init();
    let mut args = std::env::args().skip(1);
    let wait = args.next().and_then(|s| s.parse().ok()).unwrap_or(30);
    let (jobs, inbox) = channel::<Job>();
    let to = jobs.clone();
    let wire = Wire::attach(move |signal| {
        let _ = to.send(Box::new(move |cli: &mut Cli| match signal {
            Signal::Up => cli.say(format!("{LOCAL}: up")),
            Signal::Down(why) => cli.say(format!("{LOCAL}: down: {why}")),
            Signal::Event(e) => cli.hear(&e.server, &e.name, e.payload),
        }));
    });
    let mut cli = Cli {
        machines: Machines::default(),
        net: Net::start(&wire),
        wire,
        jobs,
        began: Instant::now(),
    };
    start(&mut cli);
    kept::load(&mut cli, |_| {});
    if let (Some(url), Some(file)) = (args.next(), args.next()) {
        let token = std::fs::read_to_string(file).expect("a token file");
        let args = json!({ "url": url, "token": token.trim(), "name": "box" });
        cli.call_on(Some(LOCAL), "add_server", args, |cli, reply| {
            cli.say(match reply {
                Ok(_) => "added".into(),
                Err(e) => format!("could not add it: {e}"),
            });
        });
    }
    let until = Instant::now() + Duration::from_secs(wait);
    while let Ok(job) = inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
        job(&mut cli);
    }
}
