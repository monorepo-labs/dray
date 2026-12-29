//! `useTranscriptionSettings` (`hooks/useTranscription.ts`): what the tab reads
//! and writes, on this machine and on every connected server that can transcribe.

use std::collections::HashMap;

use serde::Deserialize;
use ui_base::{App, Reply, Value, error_text, json};

/// This machine, among the servers.
pub const LOCAL: &str = "local";

/// One model of the catalog.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub languages: String,
    pub size_bytes: u64,
    pub speed: u32,
    pub accuracy: u32,
    /// The languages to pick from, on a model that is told which to expect.
    pub picks: Vec<Language>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Language {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub name: String,
}

/// `transcription_status`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Status {
    pub models: Vec<Model>,
    pub installed: Vec<String>,
    pub selected_model: Option<String>,
    /// The code of the picked one of a model's `picks`.
    pub language: String,
    pub recommended: String,
    pub devices: Vec<Device>,
    pub selected_device: Option<String>,
    pub mute_while_recording: bool,
    pub ready: bool,
    pub downloads: Vec<Progress>,
    pub unsupported: Option<String>,
    pub transcribe_on: Option<String>,
}

/// `transcription_download_progress`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    model_id: String,
    received: u64,
    total: u64,
    error: Option<String>,
    cancelled: bool,
}

/// How far one download has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Got {
    pub received: u64,
    pub total: u64,
}

impl Got {
    pub fn percent(self) -> u32 {
        (self.received as f64 / self.total.max(1) as f64 * 100.0).round() as u32
    }
}

/// What the tab needs of a `ServerInfo`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub status: String,
    pub transcription: bool,
    pub cloud: bool,
}

/// One machine's transcription as last read: its status, or why it could not be read.
pub type Machine = Result<Status, String>;

#[derive(Default)]
pub struct Transcription {
    /// Connected, and able to run a model. A Dray Cloud machine is the reader's
    /// for one task, never a place to keep hundreds of megabytes of weights.
    pub servers: Vec<Server>,
    /// `servers_changed` came before the first `list_servers` answered.
    pub heard: bool,
    /// None for a machine whose first read is still out.
    pub machines: HashMap<String, Machine>,
    pub downloads: HashMap<String, HashMap<String, Got>>,
    /// Why a model's last download failed, until the next try, so its row can say.
    pub failed: HashMap<String, HashMap<String, String>>,
    /// The tab is on screen.
    pub shown: bool,
    /// The model whose bin was pressed. One, so two rows never ask at once.
    pub confirming: Option<String>,
    /// Whose models the list shows, where the reader switched it by hand. Left
    /// alone it follows "Transcribe on", since those are the models in use.
    pub viewing: Option<String>,
}

/// What a server older than its transcription commands answers to them.
pub fn too_old(error: &str) -> bool {
    error.starts_with("unknown command")
}

/// What the reader calls a machine.
pub fn server_name(state: &Transcription, id: &str) -> String {
    if id == LOCAL {
        return format!("This {MACHINE}");
    }
    let server = state.servers.iter().find(|s| s.id == id);
    server.map_or(id, |s| &s.name).to_string()
}

/// What copy calls the machine the app runs on.
pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

impl Transcription {
    fn land(&mut self, server: &str, reply: Reply) {
        let status = reply
            .map_err(|e| error_text(&e))
            .and_then(|v| serde_json::from_value::<Status>(v).map_err(|e| e.to_string()));
        match &status {
            // One this window never started draws its bar too: `dray transcription
            // download` over SSH, or one from before the app last closed.
            Ok(status) => {
                let mine = self.downloads.entry(server.into()).or_default();
                let failed = self.failed.entry(server.into()).or_default();
                failed.retain(|id, _| {
                    !status.installed.contains(id) && !status.downloads.iter().any(|d| d.model_id == *id)
                });
                for d in &status.downloads {
                    mine.entry(d.model_id.clone()).or_insert(Got {
                        received: d.received,
                        total: d.total,
                    });
                }
                mine.retain(|id, _| !status.installed.contains(id));
            }
            Err(e) => log::warn!("could not read transcription settings on {server}: {e}"),
        }
        self.machines.insert(server.into(), status);
    }

    fn drop_download(&mut self, server: &str, model: &str) {
        if let Some(mine) = self.downloads.get_mut(server) {
            mine.remove(model);
        }
        if let Some(failed) = self.failed.get_mut(server) {
            failed.remove(model);
        }
    }

    fn fail_download(&mut self, server: &str, model: &str, why: String) {
        log::warn!("downloading {model} on {server} failed: {why}");
        self.drop_download(server, model);
        self.failed.entry(server.into()).or_default().insert(model.into(), why);
    }

    /// Answers whether the download is complete. One that finished, failed or
    /// was called off stops being an entry, since the row reads its state from
    /// `installed` or `failed`. A cancel says so itself: its closing event counts as less
    /// than the total, and would read as ordinary progress.
    fn progress(&mut self, server: &str, p: Progress) -> bool {
        let done = p.received >= p.total;
        self.drop_download(server, &p.model_id);
        if let Some(e) = p.error {
            self.fail_download(server, &p.model_id, e);
        } else if !p.cancelled && !done {
            let got = Got {
                received: p.received,
                total: p.total,
            };
            self.downloads.entry(server.into()).or_default().insert(p.model_id, got);
        }
        done
    }

    /// Answers whether the machines to list changed.
    fn land_servers(&mut self, list: &Value) -> bool {
        let was = ids(&self.servers);
        let all = list.as_array().map(Vec::as_slice).unwrap_or_default();
        self.servers = all
            .iter()
            .filter_map(|s| serde_json::from_value::<Server>(s.clone()).ok())
            .filter(|s| s.transcription && s.status == "connected" && !s.cloud)
            .collect();
        ids(&self.servers) != was
    }
}

fn ids(servers: &[Server]) -> Vec<String> {
    servers.iter().map(|s| s.id.clone()).collect()
}

fn state(app: &mut App) -> &mut Transcription {
    app.part_mut()
}

/// Asks one machine by name. This one's answers are the app's own: its
/// microphones and its "Transcribe on", which the server beside it knows nothing of.
fn ask(app: &mut App, server: &str, cmd: &str, args: Value, land: impl FnOnce(&mut App, Reply) + Send + 'static) {
    app.call_to(Some(server), cmd, args, move |app, reply, _| land(app, reply));
}

/// Reads one machine's status again.
pub fn refresh(app: &mut App, server: &str) {
    let at = server.to_string();
    ask(app, server, "transcription_status", json!({}), move |app, reply| {
        state(app).land(&at, reply);
    });
}

fn refresh_all(app: &mut App) {
    refresh(app, LOCAL);
    for id in ids(&state(app).servers) {
        refresh(app, &id);
    }
}

/// The tab came on screen. Listing microphones is a real cost on the machine,
/// so nothing is read before somebody looks.
pub fn show(app: &mut App) {
    let state = state(app);
    state.shown = true;
    state.confirming = None;
    state.viewing = None;
    refresh_all(app);
}

pub fn hide(app: &mut App) {
    state(app).shown = false;
}

/// The link came up. What was asked while it was down has failed, so a tab on
/// screen reads again.
pub fn connected(app: &mut App) {
    state(app).heard = false;
    app.call("list_servers", json!({}), |app, reply, _| {
        // A server with no list of others answers `unknown command`: a list of none.
        let Ok(list) = reply else { return };
        if !state(app).heard {
            land_servers(app, &list);
        }
    });
    if state(app).shown {
        refresh_all(app);
    }
}

fn land_servers(app: &mut App, list: &Value) {
    if state(app).land_servers(list) && state(app).shown {
        refresh_all(app);
    }
}

pub fn event(app: &mut App, name: &str, payload: &Value) {
    match name {
        "servers_changed" => {
            state(app).heard = true;
            land_servers(app, payload);
        }
        // Heard with the tab shut too: a download outlives the page that began it.
        "transcription_download_progress" => {
            let Ok(progress) = serde_json::from_value::<Progress>(payload.clone()) else {
                return;
            };
            let on = app.machines.from().to_string();
            if state(app).progress(&on, progress) {
                refresh(app, &on);
            }
        }
        // `dray transcription rm|use`, which no click here saw.
        "transcription_changed" => {
            let on = app.machines.from().to_string();
            refresh(app, &on);
        }
        _ => {}
    }
}

/// Starts a download. The row turns to a bar on the click: the first progress
/// event can be seconds away on a slow link.
pub fn download(app: &mut App, server: &str, model: &str) {
    let seed = Got { received: 0, total: 1 };
    state(app).drop_download(server, model);
    let mine = state(app).downloads.entry(server.into()).or_default();
    mine.insert(model.into(), seed);
    let (at, id) = (server.to_string(), model.to_string());
    let args = json!({ "modelId": model });
    ask(app, server, "download_transcription_model", args, move |app, reply| {
        if let Err(e) = reply {
            state(app).fail_download(&at, &id, error_text(&e));
        }
        refresh(app, &at);
    });
}

/// Calls off a download. The row offers Download again on the click, a moment
/// before the server has deleted its partial file.
pub fn cancel_download(app: &mut App, server: &str, model: &str) {
    state(app).drop_download(server, model);
    let args = json!({ "modelId": model });
    ask(app, server, "cancel_transcription_download", args, |_, reply| {
        if let Err(e) = reply {
            log::warn!("could not cancel download: {}", error_text(&e));
        }
    });
}

/// A write, then the machine read again. One refused changes nothing on screen.
fn write(app: &mut App, server: &str, cmd: &'static str, args: Value) {
    let at = server.to_string();
    ask(app, server, cmd, args, move |app, reply| match reply {
        Ok(_) => refresh(app, &at),
        Err(e) => log::warn!("{cmd} on {at}: {}", error_text(&e)),
    });
}

pub fn remove(app: &mut App, server: &str, model: &str) {
    write(app, server, "delete_transcription_model", json!({ "modelId": model }));
}

/// Tells `model` which language to expect, and fetches that language's pack
/// where this machine has not got it.
pub fn select_language(app: &mut App, server: &str, model: &str, language: &str) {
    state(app).drop_download(server, model);
    let (at, id) = (server.to_string(), model.to_string());
    let args = json!({ "language": language });
    ask(app, server, "select_transcription_language", args, move |app, reply| {
        if let Err(e) = reply {
            return log::warn!("select_transcription_language on {at}: {}", error_text(&e));
        }
        let server = at.clone();
        ask(app, &server, "transcription_status", json!({}), move |app, reply| {
            state(app).land(&at, reply);
            let got = |s: &Status| s.installed.contains(&id);
            if let Some(Ok(false)) = state(app).machines.get(&at).map(|m| m.as_ref().map(got)) {
                download(app, &at, &id);
            }
        });
    });
}

pub fn select_model(app: &mut App, server: &str, model: &str) {
    write(app, server, "select_transcription_model", json!({ "modelId": model }));
}

/// `None` is the system's default microphone.
pub fn select_device(app: &mut App, device: Option<&str>) {
    write(app, LOCAL, "select_transcription_device", json!({ "device": device }));
}

pub fn set_mute(app: &mut App, mute: bool) {
    write(app, LOCAL, "set_transcription_mute", json!({ "mute": mute }));
}

/// Sends dictation to `server`.
pub fn set_transcribe_on(app: &mut App, server: &str) {
    let server = (server != LOCAL).then_some(server);
    write(app, LOCAL, "set_transcribe_on", json!({ "server": server }));
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::far;

    type Asked = Arc<Mutex<Vec<(String, Value)>>>;

    /// An app whose wire answers from `replies` and writes down what it was asked.
    fn app(replies: &[(&str, Reply)]) -> (App, Asked) {
        wired(App::bare(), replies)
    }

    fn wired(mut app: App, replies: &[(&str, Reply)]) -> (App, Asked) {
        let asked = Asked::default();
        let cmds: Vec<&str> = replies.iter().map(|(cmd, _)| *cmd).collect();
        let replies: HashMap<_, _> = replies.iter().map(|(cmd, r)| (cmd.to_string(), r.clone())).collect();
        let log = asked.clone();
        let answer = Arc::new(move |cmd: &str, args: Value| {
            log.lock().unwrap().push((cmd.into(), args));
            replies[cmd].clone()
        });
        let here = answer.clone();
        app.answer_with(&cmds, move |cmd, args| here(cmd, args.clone()));
        far::answer_far(&app, move |cmd, args| answer(cmd, args));
        (app, asked)
    }

    fn names(asked: &Asked) -> Vec<String> {
        asked.lock().unwrap().drain(..).map(|(cmd, _)| cmd).collect()
    }

    fn progress(model: &str, received: u64, more: Value) -> Value {
        let mut p = json!({ "modelId": model, "received": received, "total": 100, "error": null, "cancelled": false });
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    }

    fn server(id: &str, more: Value) -> Value {
        let mut s = json!({ "id": id, "name": id, "status": "connected", "transcription": true, "cloud": false, "kind": "linux" });
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        s
    }

    fn got(app: &mut App, model: &str) -> Option<Got> {
        state(app).downloads.get(LOCAL)?.get(model).copied()
    }

    fn failed(app: &App, model: &str) -> Option<String> {
        app.part::<Transcription>()?.failed.get(LOCAL)?.get(model).cloned()
    }

    #[test]
    fn lists_connected_servers_that_can_transcribe() {
        let mut state = Transcription::default();
        state.land_servers(&json!([
            server("a", json!({})),
            server("down", json!({ "status": "disconnected" })),
            server("deaf", json!({ "transcription": false })),
            server("cloud", json!({ "cloud": true })),
        ]));
        assert_eq!(ids(&state.servers), ["a"]);
    }

    #[test]
    fn a_download_this_window_never_started_draws_its_bar() {
        let status = json!({ "downloads": [progress("m", 40, json!({}))] });
        let (mut app, _) = app(&[("transcription_status", Ok(status))]);
        refresh(&mut app, LOCAL);
        assert_eq!(got(&mut app, "m").map(Got::percent), Some(40));
    }

    #[test]
    fn a_read_keeps_the_newer_progress_and_drops_what_is_installed() {
        let status = json!({ "installed": ["b"], "downloads": [progress("a", 10, json!({}))] });
        let (mut app, _) = app(&[("transcription_status", Ok(status))]);
        event(
            &mut app,
            "transcription_download_progress",
            &progress("a", 60, json!({})),
        );
        event(
            &mut app,
            "transcription_download_progress",
            &progress("b", 99, json!({})),
        );
        refresh(&mut app, LOCAL);
        assert_eq!(got(&mut app, "a").map(Got::percent), Some(60));
        assert_eq!(got(&mut app, "b"), None);
    }

    #[test]
    fn a_cancel_or_a_failure_closes_the_bar_without_a_read() {
        for end in [json!({ "cancelled": true }), json!({ "error": "disk full" })] {
            let (mut app, asked) = app(&[("transcription_status", Ok(json!({})))]);
            event(
                &mut app,
                "transcription_download_progress",
                &progress("m", 50, json!({})),
            );
            let why = end["error"].as_str().map(String::from);
            event(&mut app, "transcription_download_progress", &progress("m", 0, end));
            assert_eq!(got(&mut app, "m"), None);
            assert_eq!(failed(&app, "m"), why);
            assert!(names(&asked).is_empty());
        }
    }

    #[test]
    fn a_finished_download_closes_the_bar_and_reads_again() {
        let (mut app, asked) = app(&[("transcription_status", Ok(json!({ "installed": ["m"] })))]);
        event(
            &mut app,
            "transcription_download_progress",
            &progress("m", 100, json!({})),
        );
        assert_eq!(got(&mut app, "m"), None);
        assert_eq!(names(&asked), ["transcription_status"]);
    }

    #[test]
    fn a_refused_download_gives_the_row_back_and_says_why_until_the_next_try() {
        let (mut app, asked) = app(&[
            ("transcription_status", Ok(json!({}))),
            ("download_transcription_model", Err(json!("no room"))),
        ]);
        download(&mut app, LOCAL, "m");
        assert_eq!(got(&mut app, "m"), None);
        assert_eq!(names(&asked), ["download_transcription_model", "transcription_status"]);
        assert_eq!(failed(&app, "m").as_deref(), Some("no room"));
        let running = json!({ "downloads": [progress("m", 40, json!({}))] });
        app.answers(&[("transcription_status", running)]);
        refresh(&mut app, LOCAL);
        assert_eq!(failed(&app, "m"), None, "another window tried again");
        assert_eq!(got(&mut app, "m").map(Got::percent), Some(40));
    }

    #[test]
    fn a_download_draws_an_empty_bar_until_it_says_more() {
        // Answered at once here, where the real call lasts as long as the download.
        let (mut app, _) = app(&[
            ("transcription_status", Ok(json!({}))),
            ("download_transcription_model", Ok(Value::Null)),
        ]);
        download(&mut app, LOCAL, "m");
        assert_eq!(got(&mut app, "m").map(Got::percent), Some(0));
    }

    #[test]
    fn calling_off_a_download_does_not_wait_for_the_server() {
        // Refused, so nothing but the press itself can have cleared the bar.
        let (mut app, asked) = app(&[("cancel_transcription_download", Err(json!("no")))]);
        event(
            &mut app,
            "transcription_download_progress",
            &progress("m", 50, json!({})),
        );
        cancel_download(&mut app, LOCAL, "m");
        assert_eq!(got(&mut app, "m"), None);
        let sent = asked.lock().unwrap().clone();
        assert_eq!(
            sent,
            [("cancel_transcription_download".into(), json!({ "modelId": "m" }))]
        );
    }

    #[test]
    fn every_write_says_what_react_says_and_reads_its_machine_again() {
        let ok = || Ok(Value::Null);
        let (mut app, asked) = app(&[
            ("transcription_status", Ok(json!({}))),
            ("s/transcription_status", Ok(json!({}))),
            ("select_transcription_model", ok()),
            ("s/delete_transcription_model", ok()),
            ("select_transcription_device", ok()),
            ("set_transcription_mute", ok()),
            ("set_transcribe_on", ok()),
        ]);
        select_model(&mut app, LOCAL, "m");
        remove(&mut app, "s", "m");
        select_device(&mut app, Some("USB"));
        select_device(&mut app, None);
        set_mute(&mut app, false);
        set_transcribe_on(&mut app, "s");
        set_transcribe_on(&mut app, LOCAL);
        let status = |cmd: &str| (cmd.to_string(), json!({}));
        let here = status("transcription_status");
        let write = |cmd: &str, args: Value| (cmd.to_string(), args);
        assert_eq!(
            *asked.lock().unwrap(),
            [
                write("select_transcription_model", json!({ "modelId": "m" })),
                here.clone(),
                write("s/delete_transcription_model", json!({ "modelId": "m" })),
                status("s/transcription_status"),
                write("select_transcription_device", json!({ "device": "USB" })),
                here.clone(),
                write("select_transcription_device", json!({ "device": null })),
                here.clone(),
                write("set_transcription_mute", json!({ "mute": false })),
                here.clone(),
                write("set_transcribe_on", json!({ "server": "s" })),
                here.clone(),
                write("set_transcribe_on", json!({ "server": null })),
                here,
            ]
        );
    }

    /// The app's own answers, as `dictation` gives them.
    struct Dictation(Mutex<Vec<String>>);

    impl ui_base::Part for Dictation {
        fn id(&self) -> &'static str {
            "dictation"
        }

        fn answer(&self, cmd: &str, _: &Value, _: &mut App) -> Option<ui_base::Work> {
            self.0.lock().unwrap().push(cmd.into());
            let status = json!({ "devices": [{ "name": "USB" }], "muteWhileRecording": true });
            Some(Box::new(move || Ok(status)))
        }
    }

    #[test]
    fn this_machines_answers_are_the_apps_own_and_never_the_servers() {
        static OWN: Dictation = Dictation(Mutex::new(Vec::new()));
        static PARTS: &[&dyn ui_base::Part] = &[&OWN];
        let far = [("s/transcription_status", Ok(json!({})))];
        let (mut app, asked) = wired(App::with_parts(PARTS), &far);
        select_device(&mut app, Some("USB"));
        set_mute(&mut app, true);
        set_transcribe_on(&mut app, "s");
        refresh(&mut app, "s");
        assert_eq!(names(&asked), ["s/transcription_status"]);
        let status = "transcription_status";
        assert_eq!(
            *OWN.0.lock().unwrap(),
            [
                "select_transcription_device",
                status,
                "set_transcription_mute",
                status,
                "set_transcribe_on",
                status
            ]
        );
        let here = state(&mut app).machines[LOCAL].as_ref().unwrap();
        assert_eq!(here.devices[0].name, "USB");
        assert!(here.mute_while_recording);
    }

    #[test]
    fn picking_a_language_fetches_its_pack_only_where_it_is_missing() {
        for (installed, fetched) in [(json!([]), true), (json!(["m"]), false)] {
            let (mut app, asked) = app(&[
                ("select_transcription_language", Ok(Value::Null)),
                ("transcription_status", Ok(json!({ "installed": installed }))),
                ("download_transcription_model", Ok(Value::Null)),
            ]);
            select_language(&mut app, LOCAL, "m", "es");
            let sent = asked.lock().unwrap().clone();
            assert_eq!(
                sent[0],
                ("select_transcription_language".into(), json!({ "language": "es" }))
            );
            let download = ("download_transcription_model".into(), json!({ "modelId": "m" }));
            assert_eq!(sent.contains(&download), fetched);
        }
    }

    #[test]
    fn a_refused_write_reads_nothing() {
        let (mut app, asked) = app(&[("transcription_status", Ok(json!({})))]);
        set_mute(&mut app, true);
        assert!(names(&asked).is_empty());
    }

    #[test]
    fn reads_every_machine_only_while_somebody_looks() {
        let (mut app, asked) = app(&[
            ("list_servers", Ok(json!([server("s", json!({}))]))),
            ("transcription_status", Ok(json!({}))),
            ("s/transcription_status", Ok(json!({}))),
            ("t/transcription_status", Ok(json!({}))),
        ]);
        connected(&mut app);
        assert_eq!(names(&asked), ["list_servers"]);
        show(&mut app);
        assert_eq!(names(&asked), ["transcription_status", "s/transcription_status"]);

        // The same machines again ask nothing; one more asks them all.
        event(
            &mut app,
            "servers_changed",
            &json!([server("s", json!({ "name": "new" }))]),
        );
        assert!(names(&asked).is_empty());
        event(
            &mut app,
            "servers_changed",
            &json!([server("s", json!({})), server("t", json!({}))]),
        );
        assert_eq!(names(&asked).len(), 3);

        hide(&mut app);
        event(&mut app, "servers_changed", &json!([]));
        assert!(names(&asked).is_empty());
    }

    #[test]
    fn a_machine_that_will_not_answer_keeps_its_words() {
        let (mut app, _) = app(&[(
            "transcription_status",
            Err(json!("unknown command `transcription_status`")),
        )]);
        refresh(&mut app, LOCAL);
        let Some(Err(why)) = state(&mut app).machines.get(LOCAL) else {
            panic!("it answered")
        };
        assert!(too_old(why));
    }

    #[test]
    fn opening_the_tab_forgets_the_question_and_the_list_looked_at() {
        let (mut app, _) = app(&[]);
        state(&mut app).confirming = Some("m".into());
        state(&mut app).viewing = Some("s".into());
        show(&mut app);
        let state = state(&mut app);
        assert!(state.confirming.is_none() && state.viewing.is_none());
    }
}
