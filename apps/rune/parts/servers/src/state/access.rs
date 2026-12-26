//! Remote access on a server, sharing through it, and the code that pairs a device.

use super::*;

/// Remote's chip: off asks for the way in, on asks before going off.
pub fn press_remote(app: &mut App, id: &str, tx: &mut Tx) {
    let page = page_mut(app);
    let on = page.remotes.get(id).is_some_and(|r| r.on);
    let row = page.row(id);
    if on {
        row.turning_off = true;
        focus(app, tx, format!("{}/cancel", turn_off_key(id)));
    } else {
        row.picking = true;
        focus(app, tx, pick_cancel(id));
    }
}

/// The question Remote asks before going off.
pub fn turn_off_key(id: &str) -> String {
    format!("servers/{id}/remote-off")
}

/// The Cancel beside the ways in.
pub fn pick_cancel(id: &str) -> String {
    format!("servers/{id}/pick-cancel")
}

/// Picking a way is what turns Remote on. Never on here, nothing can have
/// connected, so a switch has nothing to warn of.
pub fn pick(app: &mut App, id: &str, way: Way, tx: &mut Tx) {
    let page = page_mut(app);
    let Some(remote) = page.remotes.get(id) else { return };
    let (same, used) = (remote.way() == way, remote.used.unwrap_or(true));
    let row = page.row(id);
    row.picking = false;
    if same || !used {
        turn_on(app, id, way, tx);
    } else {
        row.switching = Some(way);
    }
}

pub fn turn_on(app: &mut App, id: &str, way: Way, tx: &mut Tx) {
    let row = page_mut(app).row(id);
    row.switching = None;
    row.show_qr = true;
    switch_remote(app, id, true, Some(way), tx);
}

pub fn turn_off(app: &mut App, id: &str, tx: &mut Tx) {
    page_mut(app).row(id).turning_off = false;
    switch_remote(app, id, false, None, tx);
}

/// `way` absent keeps the one it has. Drawn at once, then as the server answers.
fn switch_remote(app: &mut App, id: &str, on: bool, way: Option<Way>, tx: &mut Tx) {
    let Some(was) = page_mut(app).remotes.get(id).cloned() else {
        return;
    };
    let next = way.unwrap_or(was.way());
    let hoped = Remote {
        on,
        tailscale: Some(next == Way::Tailscale),
        address: was.address.clone().filter(|_| on && next == was.way()),
        used: Some(was.used.unwrap_or(true) || on),
        ..Remote::default()
    };
    set_remote(app, id, hoped, tx);
    let mut args = json!({ "on": on });
    if let Some(way) = way {
        args["tailscale"] = json!(way == Way::Tailscale);
    }
    let server = id.to_string();
    let land = here(app, move |app, reply, tx| match reply {
        Ok(remote) => {
            if let Some(remote) = read(&remote) {
                set_remote(app, &server, remote, tx);
            }
        }
        Err(e) => {
            let error = Some(error_text(&e));
            set_remote(app, &server, Remote { error, ..was }, tx);
        }
    });
    call(app, id, "set_remote_access", args, land);
}

pub fn flip_sharing(app: &mut App, id: &str) {
    let page = page_mut(app);
    let Some(was) = page.sharing.get(id).cloned() else {
        return;
    };
    let on = !was.on;
    page.sharing.insert(id.into(), Sharing { on });
    let server = id.to_string();
    let land = here(app, move |app, reply, _| match reply {
        Ok(sharing) => land_sharing(app, &server, &sharing),
        Err(e) => {
            log::warn!("set_share_machines: {}", error_text(&e));
            page_mut(app).sharing.insert(server, was);
        }
    });
    call(app, id, "set_share_machines", json!({ "on": on }), land);
}

// ── the pairing code ─────────────────────────────────────────────────────────

/// The popover's name, and its button's key.
pub fn qr_menu(id: &str) -> String {
    format!("servers/{id}/qr")
}

pub fn open_qr(app: &mut App, id: &str, tx: &mut Tx) {
    let menu = qr_menu(id);
    app.open_menu(menu.clone(), ui_base::kit::At::Key(menu, rune::Side::Right));
    focus(app, tx, qr_copy(id, "address"));
    let page = page_mut(app);
    let ask = page.next();
    page.qr = Some(Qr {
        server: id.into(),
        ask,
        svg: None,
        error: None,
    });
    let land = here(app, move |app, reply, _| {
        let Some(qr) = page_mut(app).qr.as_mut().filter(|q| q.ask == ask) else {
            return;
        };
        match reply {
            Ok(svg) => qr.svg = svg.as_str().map(Into::into),
            Err(e) => qr.error = Some(error_text(&e)),
        }
    });
    call(app, id, "remote_access_qr", json!({}), land);
}

pub fn close_qr(app: &mut App, id: &str) {
    if app.menu(&qr_menu(id)).is_some() {
        app.menu = None;
    }
}

/// The button that copies the address or the token.
pub fn qr_copy(id: &str, what: &str) -> String {
    format!("servers/{id}/copy-{what}")
}

/// Copies a server's token, fetched on the press and held nowhere. It lands
/// even where the page has been left meanwhile.
pub fn copy_token(app: &mut App, id: &str) {
    let key = qr_copy(id, "token");
    call(
        app,
        id,
        "remote_access_token",
        json!({}),
        move |app, reply, tx| match reply {
            Ok(token) => copy(app, tx, key, token.as_str().unwrap_or_default().into()),
            Err(e) => log::warn!("failed to copy the token: {}", error_text(&e)),
        },
    );
}

/// Copies `text`, and ticks the button `key` for a moment once it is there.
pub fn copy(app: &mut App, tx: &mut Tx, key: String, text: String) {
    let press = page_mut(app).next();
    tx.copy_then(text, move |app: &mut App, done, _: &mut Tx| {
        if let Err(e) = done {
            return log::warn!("failed to copy: {e:?}");
        }
        page_mut(app).copied.insert(key.clone(), press);
        later(app, Duration::from_millis(1600), move |app, _| {
            let copied = &mut page_mut(app).copied;
            if copied.get(&key) == Some(&press) {
                copied.remove(&key);
            }
        });
    });
}
