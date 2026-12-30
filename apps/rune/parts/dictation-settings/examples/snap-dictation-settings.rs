//! `./snap dictation-settings`
//!
//! `fixtures/scenes.json` holds each scene's servers and what every machine
//! answers, laid over `status.json`. `fixtures/press/` holds scripts that press
//! things in them (`--script`); a write a press sends is printed, not done.

use std::collections::HashMap;
use std::sync::Arc;

use part_dictation_settings::{DictationSettings, body};
use rune::{El, Tx, col};
use ui_base::{App, Part, Place, Reply, Value, fixture, json, snapshot};

#[path = "../fixtures/far.rs"]
mod far;

const SCENES: &str = include_str!("../fixtures/scenes.json");
const STATUS: &str = include_str!("../fixtures/status.json");

const WRITES: [&str; 8] = [
    "download_transcription_model",
    "cancel_transcription_download",
    "delete_transcription_model",
    "select_transcription_model",
    "select_transcription_language",
    "select_transcription_device",
    "set_transcription_mute",
    "set_transcribe_on",
];

fn scene(app: &mut App, name: &str) {
    app.use_parts(&[&DictationSettings]);
    fixture::world(app);
    let scenes: Value = serde_json::from_str(SCENES).expect("fixtures/scenes.json");
    let scene = &scenes[name];
    let machines = scene["machines"].as_object().expect("machines");
    let mut replies: HashMap<String, Reply> = HashMap::new();
    replies.insert("list_servers".into(), Ok(scene["servers"].clone()));
    for (machine, patch) in machines {
        let mut status: Value = serde_json::from_str(STATUS).expect("fixtures/status.json");
        for (key, value) in patch.as_object().expect("a status") {
            status[key] = value.clone();
        }
        let status = match status.get("error") {
            Some(why) => Err(why.clone()),
            None => Ok(status),
        };
        let to = if machine == "local" {
            String::new()
        } else {
            format!("{machine}/")
        };
        replies.insert(format!("{to}transcription_status"), status);
        replies.extend(WRITES.map(|cmd| (format!("{to}{cmd}"), Ok(Value::Null))));
    }
    let cmds: Vec<String> = replies.keys().cloned().collect();
    let cmds: Vec<&str> = cmds.iter().map(String::as_str).collect();
    let answer = Arc::new(move |cmd: &str, args: Value| {
        if WRITES.iter().any(|write| cmd.ends_with(write)) {
            eprintln!("sent {cmd} {args}");
        }
        replies.get(cmd).cloned().unwrap_or(snapshot::WAITING)
    });
    let here = answer.clone();
    app.answer_with(&cmds, move |cmd, args| here(cmd, args.clone()));
    far::answer_far(app, move |cmd, args| answer(cmd, args));
    if scene["waiting"] == true {
        // Read only this machine, and draw without the mount that reads them all.
        if machines.contains_key("local") {
            DictationSettings.event("transcription_changed", &json!(null), app, &mut Tx::default());
        }
        DictationSettings.connected(app);
        app.stage(SIZE, |app| page(app, Some(body(app))));
    } else {
        DictationSettings.connected(app);
        app.stage(SIZE, |app| page(app, app.draw(Place::SettingsTab("transcription"))));
    }
}

/// The settings column on its sheet: 640 wide, 32 of it at each side.
const SIZE: (f32, f32) = (640.0, 780.0);

fn page(app: &App, body: Option<El>) -> El {
    let column = col().w_full().h_full().px(32.0).pt(8.0);
    column.fill(app.look().sheet()).children(body)
}

macro_rules! scenes {
    ($($name:literal),* $(,)?) => { &[$(($name, |app| scene(app, $name))),*] };
}

fn main() {
    snapshot::run(scenes![
        "nothing-installed",
        "selected-and-downloading",
        "a-language",
        "a-language-longest",
        "a-language-downloading",
        "no-microphone",
        "microphone-picked",
        "failed",
        "unsupported",
        "two-servers",
        "on-a-server",
        "server-too-old",
        "server-failed",
        "server-reading",
        "four-servers",
        "reading",
    ]);
}
