//! `./snap dictation-settings`
//!
//! `fixtures/scenes.json` holds each scene's servers and what every machine
//! answers, laid over `status.json`. `fixtures/press/` holds scripts that press
//! things in them (`--script`); a write a press sends is printed, not done.

use std::collections::HashMap;
use std::sync::Arc;

use part_dictation_settings::{DictationSettings, body};
use rune::{El, Side, Tx, col, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Item, Menu, Size, Variant};
use ui_base::{App, Part, Place, Reply, Value, fixture, json, snapshot, type_};
use ui_settings_rows::{CardRow, IconTile, card};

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
    ($($name:literal),* $(,)?) => { &[("whats-new", picture), $(($name, |app| scene(app, $name))),*] };
}

/// What's New's picture, `changelog/tinyasr.png`: the model's row, without its size and
/// scores, and the first of its languages. 2560×1440 at `--scale 8`.
fn picture(app: &mut App) {
    const LANGUAGE: &str = "language";
    app.stage((320.0, 180.0), |app| {
        let look = app.look();
        let languages = ["English", "Hindi", "Spanish"];
        let items = languages.map(|name| Item::new(name).checked(name == "English").into());
        let menu = Menu::new(LANGUAGE, At::Key(LANGUAGE.into(), Side::Bottom), items.into());
        let menu = menu.width(136.0).align_end();
        app.float(|layer| menu.build(look, layer, |_: &mut App, _: &mut Tx| {}));
        let inside = row()
            .gap(4.0)
            .items_center()
            .child(text("English").font(type_::medium(type_::UI)).color(look.c.foreground))
            .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(look.c.muted_foreground));
        let picked = Button::new(LANGUAGE)
            .name("English")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .trailing(inside)
            .menu_open(true)
            .build(look);
        let tile = IconTile::new(&dray::WAVEFORM).build(look);
        let model = CardRow::new("TinyASR").icon(tile).child(picked).build(look);
        let shown = col().w(276.0).h(136.0).child(card(look, [model]));
        col().w_full().h_full().center().fill(look.sheet()).child(shown)
    });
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
