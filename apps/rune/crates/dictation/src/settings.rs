//! `useTranscriptionSettings`: what Settings' Transcription tab reads and
//! writes, on this machine and on every server that can transcribe.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use ui_base::rune::Tx;
use ui_base::{error_text, json, App, Reply, Value};

use crate::ask;

/// This machine, whose commands the app answers itself.
pub const LOCAL: &str = "local";

/// How far one download has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
}

/// A model on offer. `speed` and `accuracy` are out of 100.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repo: String,
    pub size_bytes: u64,
    pub languages: String,
    pub speed: u8,
    pub accuracy: u8,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    pub model_id: String,
    pub received: u64,
    pub total: u64,
}

/// One machine's transcription, as `transcription_status` answers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub models: Vec<Model>,
    /// Ids of the models on its disk.
    pub installed: Vec<String>,
    pub selected_model: Option<String>,
    pub recommended: String,
    /// Empty on a server, which has no microphone to offer.
    #[serde(default)]
    pub devices: Vec<Device>,
    pub selected_device: Option<String>,
    #[serde(default)]
    pub mute_while_recording: bool,
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub downloads: Vec<Running>,
    /// Why this machine cannot run a model at all, where it cannot.
    pub unsupported: Option<String>,
    /// The server this machine's dictation runs on, `None` for itself.
    pub transcribe_on: Option<String>,
}

/// The fields of `list_servers`' rows this tab decides by.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub name: String,
    pub status: String,
    #[serde(default)]
    pub transcription: bool,
    #[serde(default)]
    pub cloud: bool,
}

/// The servers Settings can manage models on: connected, and able to run one.
/// A Dray Cloud machine is the reader's for one task, never a place to keep
/// several hundred megabytes of weights.
pub fn transcription_servers(servers: Vec<Server>) -> Vec<Server> {
    let able = |s: &Server| s.transcription && s.status == "connected" && !s.cloud;
    servers.into_iter().filter(able).collect()
}

/// What a server older than its transcription commands answers to them.
pub fn too_old(error: &str) -> bool {
    error.starts_with("unknown command")
}

/// Every machine's, by its id.
#[derive(Default)]
pub struct Transcription {
    /// As last read, or why it could not be. No entry while the first read is out.
    pub machines: HashMap<String, Result<Status, String>>,
    downloads: HashMap<String, BTreeMap<String, Progress>>,
}

impl Transcription {
    /// How far `model` has got on `server`, where it is downloading.
    pub fn download(&self, server: &str, model: &str) -> Option<Progress> {
        self.downloads.get(server)?.get(model).copied()
    }

    fn running(&mut self, server: &str) -> &mut BTreeMap<String, Progress> {
        self.downloads.entry(server.into()).or_default()
    }

    fn land(&mut self, server: &str, status: Result<Status, String>) {
        if let Ok(status) = &status {
            let mine = self.running(server);
            // One this window never started — `dray transcription download` over
            // SSH, or before Settings last closed — draws its bar too.
            for d in &status.downloads {
                let at = Progress {
                    received: d.received,
                    total: d.total,
                };
                mine.entry(d.model_id.clone()).or_insert(at);
            }
            mine.retain(|id, _| !status.installed.contains(id));
        }
        self.machines.insert(server.into(), status);
    }
}

fn state(app: &mut App) -> &mut Transcription {
    app.part_mut::<Transcription>()
}

/// [`ask`], of whichever machine. Another server's goes as React's transport
/// sends it, through `server_invoke`.
fn ask_on(
    app: &mut App,
    server: &str,
    cmd: &'static str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if server == LOCAL {
        return ask(app, cmd, args, land);
    }
    app.call(
        "server_invoke",
        json!({ "server": server, "cmd": cmd, "args": args }),
        land,
    );
}

/// Settings opened: reads this machine and each of `servers`. Listing the
/// microphones is a real system call, so nothing reads before then.
pub fn open(app: &mut App, servers: &[String]) {
    refresh(app, LOCAL);
    for server in servers {
        refresh(app, server);
    }
}

pub fn refresh(app: &mut App, server: &str) {
    let of = server.to_string();
    ask_on(app, server, "transcription_status", json!({}), move |app, reply, _| {
        let status = reply
            .map_err(|e| error_text(&e))
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
        if let Err(e) = &status {
            log::warn!("could not read transcription settings on {of}: {e}");
        }
        state(app).land(&of, status);
    });
}

/// `transcription_download_progress` and `transcription_changed`, from this
/// process or from the server. Heard whether or not Settings is open: a
/// download outlives the page that started it.
pub fn event(app: &mut App, name: &str, payload: &Value, _: &mut Tx) {
    let server = payload["server"].as_str().unwrap_or(LOCAL).to_string();
    match name {
        // `dray transcription rm|use`, which no click here saw.
        "transcription_changed" => refresh(app, &server),
        "transcription_download_progress" => {
            let Some(model) = payload["modelId"].as_str() else {
                return;
            };
            let at = Progress {
                received: payload["received"].as_u64().unwrap_or(0),
                total: payload["total"].as_u64().unwrap_or(0),
            };
            let error = payload["error"].as_str();
            let done = at.received >= at.total;
            // `cancelled` is said, since a cancel ends short of the total and
            // reads as ordinary progress otherwise.
            if error.is_some() || payload["cancelled"] == true || done {
                state(app).running(&server).remove(model);
            } else {
                state(app).running(&server).insert(model.into(), at);
            }
            if let Some(error) = error {
                log::warn!("downloading {model} on {server} failed: {error}");
            }
            if done {
                refresh(app, &server);
            }
        }
        _ => {}
    }
}

pub fn download(app: &mut App, server: &str, model: &str) {
    // At once, so the row shows a bar on the click and not after the first
    // chunk, which on a slow link is seconds.
    state(app)
        .running(server)
        .insert(model.into(), Progress { received: 0, total: 1 });
    let (of, id) = (server.to_string(), model.to_string());
    ask_on(
        app,
        server,
        "download_transcription_model",
        json!({ "modelId": model }),
        move |app, reply, _| {
            if let Err(e) = reply {
                log::warn!("download failed: {}", error_text(&e));
                state(app).running(&of).remove(&id);
            }
            refresh(app, &of);
        },
    );
}

/// Calls off a download. The row goes back at once: the machine stops between
/// chunks, which can be a moment.
pub fn cancel_download(app: &mut App, server: &str, model: &str) {
    state(app).running(server).remove(model);
    ask_on(
        app,
        server,
        "cancel_transcription_download",
        json!({ "modelId": model }),
        |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("could not cancel download: {}", error_text(&e));
            }
        },
    );
}

pub fn remove(app: &mut App, server: &str, model: &str) {
    write(app, server, "delete_transcription_model", json!({ "modelId": model }));
}

pub fn select_model(app: &mut App, server: &str, model: Option<&str>) {
    write(app, server, "select_transcription_model", json!({ "modelId": model }));
}

/// `None` is the system's default.
pub fn select_device(app: &mut App, device: Option<&str>) {
    write(app, LOCAL, "select_transcription_device", json!({ "device": device }));
}

pub fn set_mute(app: &mut App, mute: bool) {
    write(app, LOCAL, "set_transcription_mute", json!({ "mute": mute }));
}

pub fn set_transcribe_on(app: &mut App, server: &str) {
    let server = (server != LOCAL).then_some(server);
    write(app, LOCAL, "set_transcribe_on", json!({ "server": server }));
}

/// A write, then the machine read again. One that failed is left to the log and
/// the machine as it was, as React's rejected promise leaves it.
fn write(app: &mut App, server: &str, cmd: &'static str, args: Value) {
    let of = server.to_string();
    ask_on(app, server, cmd, args, move |app, reply, _| match reply {
        Ok(_) => refresh(app, &of),
        Err(e) => log::warn!("{cmd}: {}", error_text(&e)),
    });
}
