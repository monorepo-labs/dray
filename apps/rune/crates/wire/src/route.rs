//! Which server a call goes to, and what its answer's paths are called here.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::paths::{LOCAL, SCHEME, qualify, split_path};

/// Which server each session lives on, absent for This Mac. A session never
/// moves servers, but a wrong note would send its every call and picture to
/// one it is not on, so only a server's own word on a session writes here.
#[derive(Default)]
pub(crate) struct Sessions(Mutex<(HashMap<String, String>, u64)>);

impl Sessions {
    /// This Mac saying it holds one clears an older note.
    pub(crate) fn note(&self, session: &str, server: &str) {
        let mut held = self.0.lock().unwrap();
        let moved = if server == LOCAL {
            held.0.remove(session).is_some()
        } else {
            held.0.insert(session.into(), server.into()).as_deref() != Some(server)
        };
        held.1 += moved as u64;
    }

    pub(crate) fn server_of(&self, session: &str) -> String {
        let held = self.0.lock().unwrap();
        held.0.get(session).map_or(LOCAL, String::as_str).into()
    }

    pub(crate) fn version(&self) -> u64 {
        self.0.lock().unwrap().1
    }
}

/// Qualifies the path fields of a project, index item or snapshot, and of a
/// send's or fork's `snapshot`. Events inside are left as the agent wrote them.
/// With `note`, files each session as `server`'s, so that is for the server's
/// own answers alone.
pub(crate) fn qualify_as(value: &mut Value, server: &str, note: Option<&Sessions>) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(|v| qualify_as(v, server, note)),
        Value::Object(record) => {
            for key in ["cwd", "projectPath", "path"] {
                if let Some(Value::String(path)) = record.get_mut(key) {
                    *path = qualify(path, server);
                }
            }
            if let Some(snapshot) = record.get_mut("snapshot") {
                qualify_as(snapshot, server, note);
            }
            if let (Some(sessions), Some(id)) = (note, record.get("sessionId").and_then(Value::as_str)) {
                sessions.note(id, server);
            }
        }
        _ => {}
    }
}

/// Commands whose answer names project or session paths. A remote answer to one
/// is qualified before any caller sees it.
const QUALIFIED: &[&str] = &[
    "list_projects",
    "add_project",
    "github_repos",
    "clone_github_repo",
    "remove_project",
    "set_project_space",
    "set_project_runs_on",
    "move_project",
    "retag_space",
    "list_session_index_items",
    "session_index_item",
    "detach_session",
    "attach_session",
    "remove_session_worktree",
    "set_session_flags",
    "get_session_by_id",
    "fork_session",
    "send_msg",
    "start_pr_session",
    "read_file",
    "list_bots",
    "create_bot",
    "start_bot",
    "finish_bot_move",
    "import_scan",
    "import_sessions",
    "import_unpack",
];

/// `cmd`'s answer from `server`, under the names this app knows its paths by.
pub(crate) fn qualify_answer(cmd: &str, answer: &mut Value, server: &str, sessions: &Sessions) {
    if QUALIFIED.contains(&cmd) {
        qualify_as(answer, server, Some(sessions));
    }
}

/// An event from `server`, its paths qualified and its session noted.
pub(crate) fn qualify_event(event: &str, payload: &mut Value, server: &str, sessions: &Sessions) {
    if server == LOCAL {
        return;
    }
    // A home terminal is opened inside a session from any machine, so it names
    // the session without being where the session lives.
    let home_shell = event == "terminal_started" && truthy(&payload["home"]);
    if let (false, Some(id)) = (home_shell, payload["sessionId"].as_str()) {
        sessions.note(id, server);
    }
    match event {
        "session_created" | "session_changed" | "session_model_changed" => qualify_as(payload, server, Some(sessions)),
        "projects_changed" => qualify_as(payload, server, None),
        "doc_changed" => {
            if let Value::String(path) = payload {
                *path = qualify(path, server);
            }
        }
        _ => {}
    }
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}

/// Unwraps every qualified argument, top level and strings inside arrays, and
/// answers the one server they name. Two servers in one call is a bug in the
/// caller, refused rather than sent half to each.
pub(crate) fn unwrap_args(args: &mut Value) -> Result<Option<String>, String> {
    let mut server: Option<String> = None;
    let mut take = |value: &mut Value| -> Result<(), String> {
        let Value::String(text) = value else { return Ok(()) };
        if !text.starts_with(SCHEME) {
            return Ok(());
        }
        let (on, path) = split_path(text);
        if let Some(first) = server.as_deref().filter(|first| *first != on) {
            return Err(format!("one call names two servers ({first}, {on})"));
        }
        server = Some(on.into());
        *text = path.into();
        Ok(())
    };
    for value in args.as_object_mut().into_iter().flat_map(Map::values_mut) {
        match value {
            Value::Array(list) => list.iter_mut().try_for_each(&mut take)?,
            value => take(value)?,
        }
    }
    Ok(server)
}

/// Commands that name a session but act on this Mac (its browser tabs, its
/// banners, the island's pick and its done pill) and so never follow the
/// session to its server.
pub(crate) fn on_this_mac(cmd: &str) -> bool {
    cmd.starts_with("browser_") || ["notify_session", "set_app_selection", "island_done"].contains(&cmd)
}

/// What the React app answers itself rather than its server: the browser,
/// dictation, banners, the updater, the server list, opening apps. Here each is
/// answered by the part that owns it, through [`crate::Wire::answer`]. One
/// nobody has taken yet goes to the server, as it does in a plain browser. A
/// test holds the list to the desktop app's own.
pub const APP_COMMANDS: &[&str] = &[
    "list_servers",
    "local_server",
    "add_server",
    "remove_server",
    "server_unfinished",
    "save_server_cache",
    "server_caches",
    "reconnect_servers",
    "server_invoke",
    "server_cancel",
    "terminal_events",
    "update_server",
    "restart_server_now",
    "servers_behind",
    "set_server_beta",
    "ignore_server_update",
    "check_server_update",
    "latest_dray",
    "forward_port",
    "add_ssh_server",
    "cancel_add_server",
    "set_server_on",
    "network_offline",
    "network_hint",
    "draws_in_software",
    "rename_server",
    "set_server_address",
    "trust_host_key",
    "survey_server",
    "install_on_server",
    "run_server_login",
    "run_gh_login",
    "note_merge_for_star",
    "star_dray",
    "upload_attachment",
    "carry_bot",
    "resume_boat",
    "extend_boat",
    "cloud_info",
    "cloud_bot_size",
    "set_cloud_bot_size",
    "start_cloud_machine",
    "drop_cloud_machine",
    "save_cloud_transcript",
    "cloud_transcript",
    "paste_attachments",
    "pick_paths",
    "read_file",
    "browser_open",
    "browser_tabs",
    "browser_history",
    "browser_activate",
    "browser_close",
    "browser_move",
    "browser_nav",
    "browser_layout",
    "browser_pins",
    "browser_shutter_ready",
    "browser_devtools",
    "browser_pick",
    "browser_snapshot",
    "browser_profiles",
    "browser_profile_create",
    "browser_profile_rename",
    "browser_profile_delete",
    "browser_profile_per_task",
    "browser_profile_pick",
    "browser_profile_space",
    "browser_profile_space_rename",
    "browser_session_spaces",
    "chromium_status",
    "chromium_download",
    "chromium_remove",
    "notify_session",
    "set_window_urgent",
    "check_update",
    "install_update",
    "confirm_quit",
    "dismiss_quit",
    "list_open_apps",
    "open_in_app",
    "configure_island",
    "island_running",
    "set_app_selection",
    "set_shown_chats",
    "idle_seconds",
    "machine_name",
    "island_done",
    "island_prefs",
    "set_island_pref",
    "island_voice_model",
    "download_island_voice_model",
    "delete_island_voice_model",
    "open_login_terminal",
    "run_agent_login",
    "update_agent_in_terminal",
    "install_agent_in_terminal",
    "install_gh_in_terminal",
    "transcription_status",
    "download_transcription_model",
    "cancel_transcription_download",
    "delete_transcription_model",
    "select_transcription_model",
    "select_transcription_language",
    "select_transcription_device",
    "set_transcription_mute",
    "set_transcribe_on",
    "start_transcription",
    "transcription_level",
    "stop_transcription",
    "retry_transcription",
    "discard_recording",
    "cancel_transcription",
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;

    #[test]
    fn this_macs_own_word_on_a_session_undoes_a_note_that_sent_it_elsewhere() {
        let sessions = Sessions::default();
        sessions.note("t1", "machine:mac");
        assert_eq!(sessions.server_of("t1"), "machine:mac");
        let was = sessions.version();
        sessions.note("t1", "machine:mac");
        assert_eq!(sessions.version(), was, "saying it again moves nothing");
        sessions.note("t1", LOCAL);
        assert_eq!(sessions.server_of("t1"), LOCAL);
        assert_ne!(sessions.version(), was);
    }

    #[test]
    fn a_row_drawn_from_afar_is_qualified_without_noting_its_session() {
        let sessions = Sessions::default();
        let mut row = json!({ "sessionId": "t2", "cwd": "/r" });
        qualify_as(&mut row, "vps1", None);
        assert_eq!(row["cwd"], "dray://vps1/r");
        assert_eq!(sessions.server_of("t2"), LOCAL);
        qualify_as(&mut row, "vps1", Some(&sessions));
        assert_eq!(sessions.server_of("t2"), "vps1");
    }

    #[test]
    fn a_snapshots_paths_are_qualified_and_its_events_are_not() {
        let sessions = Sessions::default();
        let mut sent = json!({ "queued": false, "snapshot": {
            "sessionId": "s", "cwd": "/r/tree", "projectPath": "/r", "events": [{ "sessionId": "x", "path": "/r/a" }]
        }});
        qualify_answer("send_msg", &mut sent, "vps1", &sessions);
        assert_eq!(sent["snapshot"]["cwd"], "dray://vps1/r/tree");
        assert_eq!(sent["snapshot"]["projectPath"], "dray://vps1/r");
        assert_eq!(sent["snapshot"]["events"][0]["path"], "/r/a");
        assert_eq!(sessions.server_of("s"), "vps1");
        assert_eq!(sessions.server_of("x"), LOCAL);

        let mut other = json!({ "path": "/r" });
        qualify_answer("work_status", &mut other, "vps1", &sessions);
        assert_eq!(other["path"], "/r", "only the commands listed carry paths of ours");
    }

    #[test]
    fn events_say_where_a_session_lives_except_a_home_terminal() {
        let sessions = Sessions::default();
        let event = |name: &str, mut payload: Value| {
            qualify_event(name, &mut payload, "vps1", &sessions);
            payload
        };
        event("terminal_started", json!({ "sessionId": "home", "home": true }));
        event("session_status", json!({ "sessionId": "s" }));
        assert_eq!(event("doc_changed", json!("/r/PLAN.md")), "dray://vps1/r/PLAN.md");
        assert_eq!(
            event("projects_changed", json!([{ "path": "/r" }]))[0]["path"],
            "dray://vps1/r"
        );
        assert_eq!(
            event("session_created", json!({ "sessionId": "n", "cwd": "/r" }))["cwd"],
            "dray://vps1/r"
        );
        assert_eq!(sessions.server_of("home"), LOCAL);
        assert_eq!(sessions.server_of("s"), "vps1");
        assert_eq!(sessions.server_of("n"), "vps1");
    }

    #[test]
    fn arguments_are_unwrapped_and_name_one_server() {
        let mut args = json!({ "cwd": "dray://vps1/root/app", "paths": ["dray://vps1/a", "b"], "n": 1 });
        assert_eq!(unwrap_args(&mut args).unwrap().as_deref(), Some("vps1"));
        assert_eq!(args, json!({ "cwd": "/root/app", "paths": ["/a", "b"], "n": 1 }));
        assert_eq!(unwrap_args(&mut json!({ "cwd": "/a" })).unwrap(), None);
        assert_eq!(unwrap_args(&mut Value::Null).unwrap(), None);
        let two = unwrap_args(&mut json!({ "a": "dray://one/a", "b": "dray://two/b" }));
        assert_eq!(two.unwrap_err(), "one call names two servers (one, two)");
    }

    #[test]
    fn lists_exactly_the_commands_the_app_registers() {
        let lib = include_str!("../../../../desktop/src-tauri/src/lib.rs");
        let block = &lib[lib.find("generate_handler![").unwrap()..];
        let block = &block[..block.find("])").unwrap()];
        // TinyASR's language is picked in this app alone.
        let ours = "select_transcription_language";
        assert!(!block.contains(ours), "React has it too now: drop this exception");
        let mut registered: BTreeSet<&str> = block
            .lines()
            .filter(|line| line.starts_with(char::is_whitespace))
            .filter_map(|line| line.trim().strip_suffix(','))
            .map(|path| path.rsplit("::").next().unwrap())
            .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
            .collect();
        registered.insert(ours);
        assert_eq!(registered, APP_COMMANDS.iter().copied().collect());
    }
}
