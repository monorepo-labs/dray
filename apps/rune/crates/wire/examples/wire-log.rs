//! What the connection does, as a log: connect, `live_state`, a read, one
//! dropped, a file both ways, then every signal until it is stopped.
//!
//! ```bash
//! ./scratch start
//! DRAY_HOME=~/.dray-rune cargo run -p ui-wire --example wire-log -- 20   # seconds
//! ```

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ui_wire::{Address, Done, Event, Remotes, Reply, Signal, Wire, error_text};

/// The same server again, as another machine would be reached.
struct Again(Address);

impl Remotes for Again {
    fn call(&self, _: &str, _: u64, _: &str, _: Value, done: Done) {
        done(Err("files alone".into()));
    }
    fn cancel(&self, _: &str, _: u64) {}
    fn address(&self, _: &str) -> Result<Address, String> {
        Ok(self.0.clone())
    }
}

fn main() {
    env_logger::init();
    let home = std::env::var("DRAY_HOME").expect("name a scratch home in DRAY_HOME");
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let begun = Instant::now();
    let say = move |line: String| println!("{:>7.3}  {line:.200}", begun.elapsed().as_secs_f32());

    let (up, connected) = channel();
    let wire = Wire::attach(move |signal| match signal {
        Signal::Up => {
            say("up".into());
            let _ = up.send(());
        }
        Signal::Down(why) => say(format!("down: {why}")),
        Signal::Event(Event { server, name, payload }) => say(format!("{server} {name} {payload}")),
    });
    connected
        .recv_timeout(Duration::from_secs(30))
        .expect("no server answered");

    let ask = |cmd: &str, args: Value| -> Reply {
        let (send, reply) = channel();
        wire.call(cmd, args, move |r| drop(send.send(r)));
        reply.recv().unwrap()
    };
    let sessions = ask("list_session_index_items", json!({ "archived": false })).unwrap();
    let sessions = sessions.as_array().unwrap();
    say(format!("{} sessions", sessions.len()));
    if let Some(id) = sessions.first().map(|s| s["sessionId"].clone()) {
        let page = ask("get_session_by_id", json!({ "sessionId": id, "turns": 8 })).unwrap();
        say(format!(
            "read {id}: {} events",
            page["events"].as_array().unwrap().len()
        ));
        let (send, reply) = channel();
        let read = wire.call_to(None, "get_session_by_id", json!({ "sessionId": id }), move |r| {
            drop(send.send(r))
        });
        read.cancel();
        say(format!(
            "dropped a read: {}",
            error_text(&reply.recv().unwrap().unwrap_err())
        ));
    }
    say(format!("an unknown command: {:?}", ask("no_such_command", Value::Null)));

    let home = std::path::Path::new(&home);
    let read = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
    let port = read("serve-port").lines().next().unwrap().to_string();
    let at = Address::of_socket(&format!("ws://127.0.0.1:{port}"), read("serve-token").trim(), None);
    wire.reach(Arc::new(Again(at)));
    let sent = std::env::temp_dir().join("wire-log.png");
    std::fs::write(&sent, vec![7; 600 << 10]).unwrap();
    let args = json!({ "server": "again", "path": sent, "id": "u" });
    let landed = ask("upload_attachment", args).unwrap();
    say(format!("uploaded to {landed}"));
    let landed = landed.as_str().unwrap();
    for (path, ask) in [(landed, None), (landed, Some((600 << 10) - 4)), ("/etc/passwd", None)] {
        let (send, got) = channel();
        let far = ui_wire::qualify(path, "again");
        wire.file(&far, ask.map(|first| (first, None)), move |file| drop(send.send(file)));
        let got = got.recv().unwrap();
        say(format!(
            "{far} from {ask:?}: {:?}",
            got.map(|f| (f.kind, f.span, f.body.len()))
        ));
    }
    // The same server's as This Mac's own, whose limits are what stand between
    // a path in a message and the disk.
    let folder = std::path::Path::new(landed).parent().unwrap();
    let endless = folder.join("wire-log-endless.png");
    std::os::unix::fs::symlink("/dev/zero", &endless).unwrap();
    let above = folder.join("../../../serve-token");
    assert!(above.is_file());
    for path in [
        landed,
        sent.to_str().unwrap(),
        above.to_str().unwrap(),
        endless.to_str().unwrap(),
    ] {
        let (send, got) = channel();
        wire.file(path, None, move |file| drop(send.send(file)));
        let got = got.recv().unwrap();
        say(format!("{path} here: {:?}", got.map(|f| (f.kind, f.body.len()))));
    }
    let _ = std::fs::remove_file(endless);
    let _ = std::fs::remove_file(landed);
    let _ = std::fs::remove_file(sent);
    std::thread::sleep(Duration::from_secs(seconds));
    say(format!("offline: {}", wire.offline()));
}
