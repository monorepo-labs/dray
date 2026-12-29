//! What a row's ⋯, its switch and its lines do.

use super::*;

pub fn rename(app: &mut App, id: &str, tx: &mut Tx) {
    let Some(server) = server(app, id) else { return };
    let name = if server.named {
        server.name.clone()
    } else {
        String::new()
    };
    let page = page_mut(app);
    page.confirming = None;
    page.renaming = Some((id.into(), TextEdit::new(&name)));
    focus(app, tx, rename_field(id));
}

pub fn rename_field(id: &str) -> String {
    format!("servers/{id}/rename/text")
}

/// An empty name puts back the server's own.
pub fn commit_rename(app: &mut App) {
    if let Some((id, name)) = page_mut(app).renaming.take() {
        page_mut(app).link_errors.remove(&id);
        let args = json!({ "id": id, "name": name.text });
        let land = here(app, move |app, reply, _| {
            if let Err(e) = reply {
                page_mut(app).link_errors.insert(id, error_text(&e));
            }
        });
        app.call("rename_server", args, land);
    }
}

pub fn ask_remove(app: &mut App, id: &str, _: &mut Tx) {
    let page = page_mut(app);
    page.unfinished.remove(id);
    page.drop_remote_asks(id);
    page.confirming = Some(Confirm::Remove(id.into()));
    focus_from_menu(app, format!("{}/cancel", ask_key(id)));
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        let titles = reply.ok().and_then(|r| read(&r)).unwrap_or_default();
        page_mut(app).unfinished.insert(server, titles);
    });
    app.call("server_unfinished", json!({ "id": id }), land);
}

pub fn ask_unlink(app: &mut App, id: &str, _: &mut Tx) {
    let page = page_mut(app);
    page.renaming = None;
    page.drop_remote_asks(id);
    page.confirming = Some(Confirm::Unlink(id.into()));
    focus_from_menu(app, format!("{}/cancel", ask_key(id)));
}

/// The question a row is asking.
pub fn ask_key(id: &str) -> String {
    format!("servers/{id}/confirm")
}

pub fn confirm(app: &mut App) {
    match page_mut(app).confirming.take() {
        Some(Confirm::Remove(id)) => send(app, "remove_server", json!({ "id": id })),
        Some(Confirm::Unlink(id)) => {
            page_mut(app).link_errors.remove(&id);
            let server = id.clone();
            let land = here(app, move |app, reply, _| {
                let error = match reply {
                    Ok(done) => done["warning"].as_str().map(str::to_string),
                    Err(e) => Some(error_text(&e)),
                };
                if let Some(error) = error {
                    page_mut(app).link_errors.insert(server, error);
                }
            });
            call(app, &id, "org_unlink", json!({}), land);
        }
        None => {}
    }
}

/// Starts a server's link flow and opens its approve page with `org` picked,
/// which is how it moves between orgs too. Only a signed-in browser may put a
/// server in an org.
pub fn link_to(app: &mut App, id: &str, org: Option<String>) {
    page_mut(app).link_errors.remove(id);
    let (server, asked) = (id.to_string(), opening(app));
    call(app, id, "org_link_start", json!({}), move |app, reply, tx| {
        land_link(app, &server, org.as_deref(), asked, reply, tx);
    });
}

/// The approve page opens even where Settings has been left since. Why it did
/// not is said only on the page that asked.
pub fn land_link(app: &mut App, id: &str, org: Option<&str>, asked: Option<u64>, reply: Reply, tx: &mut Tx) {
    let opened = reply
        .map_err(|e| error_text(&e))
        .and_then(|pending| open_link(id, &pending, org, tx));
    if let Err(e) = opened
        && opening(app) == asked
    {
        page_mut(app).link_errors.insert(id.into(), e);
    }
}

fn open_link(id: &str, pending: &Value, org: Option<&str>, tx: &mut Tx) -> Result<(), String> {
    let url = pending["url"].as_str().unwrap_or_default();
    let url = match org {
        Some(org) => format!("{url}&org={}", encoded(org)),
        None => url.into(),
    };
    let id = id.to_string();
    // The address carries the link's code, so no log of a failure may name it.
    tx.open_url_redacted_then(&url, move |app: &mut App, opened, _| {
        if let Err(e) = opened
            && page(app).is_some_and(|p| p.open)
        {
            page_mut(app).link_errors.insert(id, e.to_string());
        }
    })
    .map_err(|e| e.to_string())
}

/// `encodeURIComponent`.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// A server just added is not connected for a moment, and the link flow is the
/// server's own, so it is asked until it answers.
pub fn link_when_up(app: &mut App, server: String, org: String, tries: u32) {
    let id = server.clone();
    call(app, &id, "org_link_start", json!({}), move |app, reply, tx| {
        let opened = reply
            .map_err(|e| error_text(&e))
            .and_then(|pending| open_link(&server, &pending, Some(&org), tx));
        match opened {
            Ok(()) => {}
            Err(_) if tries > 1 => later(app, Duration::from_secs(1), move |app, _| {
                link_when_up(app, server, org, tries - 1);
            }),
            Err(e) => log::warn!("could not link {server}: {e}"),
        }
    });
}

pub fn cancel_link(app: &mut App, id: &str) {
    page_mut(app).link_errors.remove(id);
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        if let Err(e) = reply {
            page_mut(app).link_errors.insert(server, error_text(&e));
        }
    });
    call(app, id, "org_link_cancel", json!({}), land);
}

pub fn new_org(app: &App, tx: &mut Tx) {
    let url = format!("{}/app/new", site(app));
    if let Err(e) = tx.open_url(&url) {
        log::warn!("could not open {url}: {e}");
    }
}

// ── connecting ───────────────────────────────────────────────────────────────

pub fn set_on(app: &mut App, id: &str, on: bool) {
    send(app, "set_server_on", json!({ "id": id, "on": on }));
}

/// Tries a server again, or sets Dray up on it where that is what it lacks.
pub fn retry(app: &mut App, id: &str, tx: &mut Tx) {
    let Some(server) = server(app, id) else { return };
    match (&server.fix, &server.ssh) {
        (Some(Fix::Install), Some(line)) => {
            let ask = ServerAsk::SetUp {
                id: id.into(),
                line: line.clone(),
                name: server.name.clone(),
            };
            app.act(Action::Server(ask), tx);
        }
        _ => set_on(app, id, true),
    }
}

pub fn check_host_key(app: &mut App, id: &str, tx: &mut Tx) {
    let Some(ServerInfo {
        ssh: Some(line),
        fix: Some(fix),
        ..
    }) = server(app, id)
    else {
        return;
    };
    let ask = ServerAsk::Trust {
        id: id.into(),
        line: line.clone(),
        fix: json!(fix),
    };
    app.act(Action::Server(ask), tx);
}

/// The tunnel's new address, for a row whose old one is gone. A pasted connect
/// line is taken whole.
pub fn save_address(app: &mut App, id: &str) {
    let row = page_mut(app).row(id);
    if row.address_busy || row.address.text.trim().is_empty() {
        return;
    }
    row.address_busy = true;
    row.address_error = None;
    let (url, _) = split_connect_line(&row.address.text);
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        let row = page_mut(app).row(&server);
        if !std::mem::take(&mut row.address_busy) {
            return;
        }
        row.address_error = reply.err().map(|e| error_text(&e));
    });
    app.call("set_server_address", json!({ "id": id, "url": url }), land);
}

pub fn resume(app: &mut App, id: &str) {
    send(app, "resume_boat", json!({ "id": id }));
}

// ── updates ──────────────────────────────────────────────────────────────────

/// Says `said` under the row, and takes it back after `wait` unless something
/// else has been said since: a verdict, not a state.
fn verdict(app: &mut App, id: &str, said: &str, wait: Option<Duration>) {
    page_mut(app).update(id).said = Some(said.into());
    let Some(wait) = wait else { return };
    let (id, said) = (id.to_string(), said.to_string());
    later(app, wait, move |app, _| {
        let page = page_mut(app);
        if let Some(update) = page
            .updates
            .get_mut(&id)
            .filter(|u| u.said.as_deref() == Some(said.as_str()))
        {
            update.said = None;
        }
    });
}

pub fn check_update(app: &mut App, id: &str) {
    let update = page_mut(app).update(id);
    update.checking = true;
    update.said = None;
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        page_mut(app).update(&server).checking = false;
        match reply {
            Ok(latest) if latest.as_str().is_some_and(|v| !v.is_empty()) => page_mut(app).update(&server).said = None,
            Ok(_) => verdict(app, &server, "Up to date.", Some(Duration::from_secs(4))),
            Err(e) => verdict(app, &server, &error_text(&e), None),
        }
    });
    app.call("check_server_update", json!({ "id": id }), land);
}

/// Whether ⋯ offers Update agents. Another Mac's Dray.app updates its own, and
/// says no release to tell one that answers this from one that doesn't.
pub fn updates_agents(server: &ServerInfo, update: &Update) -> bool {
    server.connected()
        && !server.app
        && !update.checking
        && !older_than(&server.id, server.release.as_deref(), AGENT_UPKEEP)
}

pub fn update_agents(app: &mut App, id: &str) {
    let update = page_mut(app).update(id);
    update.checking = true;
    update.said = Some("Updating agents…".into());
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        page_mut(app).update(&server).checking = false;
        match reply {
            Ok(runs) => {
                let runs: Vec<AgentRun> = read(&runs).unwrap_or_default();
                let failed = runs.iter().any(|r| r.outcome == Outcome::Failed);
                let wait = (!failed).then(|| Duration::from_secs(8));
                verdict(app, &server, &agent_runs_said(&runs), wait);
            }
            Err(e) => verdict(app, &server, &error_text(&e), None),
        }
    });
    call(app, id, "update_agents", json!({}), land);
}

pub fn update_server(app: &mut App, id: &str) {
    let update = page_mut(app).update(id);
    update.busy = true;
    update.said = None;
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        let update = page_mut(app).update(&server);
        update.busy = false;
        update.said = match reply {
            Ok(answer) => (answer == "current").then(|| "No newer release is out yet.".into()),
            Err(e) => Some(error_text(&e)),
        };
    });
    app.call("update_server", json!({ "server": id }), land);
}

pub fn ask_restart(app: &mut App, id: &str, tx: &mut Tx) {
    let update = page_mut(app).update(id);
    update.asking = true;
    update.said = None;
    focus(app, tx, format!("{}/cancel", restart_key(id)));
}

/// The question Restart now asks.
pub fn restart_key(id: &str) -> String {
    format!("servers/{id}/restart")
}

pub fn restart(app: &mut App, id: &str) {
    page_mut(app).update(id).asking = false;
    let server = id.to_string();
    let land = here(app, move |app, reply, _| {
        if let Err(e) = reply {
            page_mut(app).update(&server).said = Some(error_text(&e));
        }
    });
    app.call("restart_server_now", json!({ "server": id }), land);
}

pub fn ignore_update(app: &mut App, id: &str) {
    let latest = server(app, id).and_then(|s| s.latest.clone());
    send(app, "ignore_server_update", json!({ "id": id, "version": latest }));
}

pub fn flip_beta(app: &mut App, id: &str) {
    let Some(beta) = server(app, id).map(|s| s.beta) else {
        return;
    };
    send(app, "set_server_beta", json!({ "id": id, "beta": !beta }));
}
