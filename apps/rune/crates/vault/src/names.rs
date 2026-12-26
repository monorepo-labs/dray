//! `lib/serverSecrets.ts`: the names each connected machine has saved, never a
//! value, so a card on one machine can offer a secret saved on another.

use std::time::Duration;

use serde_json::{Value, json};
use ui_base::rune::Tx;
use ui_base::{App, Reply, error_text};

use crate::{LOCAL, State, locked, machine_name, machines, server_of_session, vault};

const TRIES: u32 = 3;
const RETRY: Duration = Duration::from_secs(5);

/// A name saved on another connected machine, for the card's vault menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedElsewhere {
    pub name: String,
    pub server: String,
    pub locked: bool,
}

/// A value sealed by the machine keeping it, to answer a card with.
#[derive(Clone, Debug, PartialEq)]
pub struct Sealed {
    pub request_id: String,
    pub sealed: Value,
    /// Where it came from, as the closed card's line names it.
    pub machine: String,
}

/// Reads `server`'s saved names, where the reader could take one from it.
pub(crate) fn read(app: &mut App, server: &str) {
    if machines::reachable(app).any(|s| s == server) {
        attempt(app, server.into(), TRIES);
    }
}

/// Asks again every machine whose names never arrived. A card offering saved
/// ones calls it from `on_mount`.
pub fn read_missing(app: &mut App) {
    let held = |s: &&str| app.part::<State>().is_some_and(|state| state.names.contains_key(*s));
    let missing: Vec<String> = machines::reachable(app)
        .filter(|s| !held(s))
        .map(str::to_string)
        .collect();
    missing.into_iter().for_each(|s| attempt(app, s, TRIES));
}

/// A machine that does not answer, as one mid-restart, is asked again a few
/// times rather than read as holding nothing for the rest of the run.
fn attempt(app: &mut App, server: String, tries: u32) {
    if !app.part_mut::<State>().reading.insert(server.clone()) {
        return;
    }
    let at = server.clone();
    // A build before the vault lists names but can't seal one for another
    // machine, so it is no source; `vault_status` is what tells the two apart.
    machines::call(
        app,
        &server,
        "vault_status",
        json!({}),
        move |app, reply, _| match reply {
            Ok(_) => {
                let to = at.clone();
                machines::call(app, &to, "list_secrets", json!({}), move |app, reply, _| {
                    land(app, at, tries, reply)
                });
            }
            Err(e) if error_text(&e).contains("unknown command") => land(app, at, tries, Ok(json!([]))),
            Err(e) => land(app, at, tries, Err(e)),
        },
    );
}

fn land(app: &mut App, server: String, tries: u32, reply: Reply) {
    let state = app.part_mut::<State>();
    state.reading.remove(&server);
    match reply {
        Ok(list) => {
            let list = list.as_array().into_iter().flatten();
            let names = list.filter_map(|s| Some(s["name"].as_str()?.to_string())).collect();
            state.names.insert(server, names);
        }
        Err(_) if tries > 1 => later(app, move |app| attempt(app, server, tries - 1)),
        Err(e) => log::warn!("could not read what {server} has saved: {}", error_text(&e)),
    }
}

/// Runs `then` after [`RETRY`]; at once with no window, as a snapshot's calls do.
fn later(app: &mut App, then: impl FnOnce(&mut App) + Send + 'static) {
    let Some(handle) = app.handle() else { return then(app) };
    std::thread::spawn(move || {
        std::thread::sleep(RETRY);
        handle.update(move |app, _| then(app));
    });
}

/// Every connected machine the card's machine `here` can take a value from.
/// `with_here` counts `here` among them, for a card whose own names are
/// another machine's.
fn sources<'a>(app: &'a App, here: &str, with_here: bool) -> Vec<&'a str> {
    // A card's machine from before the vault mints no key to seal to.
    if vault(app, here).is_none() {
        return Vec::new();
    }
    machines::reachable(app).filter(|s| with_here || *s != here).collect()
}

fn saved<'a>(app: &'a App, server: &str) -> &'a [String] {
    app.part::<State>()
        .and_then(|s| s.names.get(server))
        .map_or(&[], Vec::as_slice)
}

/// Every other connected machine with `name` saved, this one first: Use
/// from's menu. A locked vault can't seal, so it comes last and is never the
/// one offered.
pub fn holders(app: &App, here: &str, name: &str) -> Vec<String> {
    let mut held = sources(app, here, false);
    held.retain(|m| saved(app, m).iter().any(|n| n == name));
    held.sort_by_key(|m| locked(app, m));
    held.into_iter().map(str::to_string).collect()
}

/// Every name saved on another machine the card can take one from, machine by
/// machine in the order Use from offers them. `with_here` lists `here`'s too:
/// a bot's card offering its task machine's copy draws that machine's names as
/// the card's own, so the bot's machine is one more to seal from.
pub fn saved_elsewhere(app: &App, here: &str, with_here: bool) -> Vec<SavedElsewhere> {
    let each = |server| {
        let locked = locked(app, server);
        saved(app, server).iter().map(move |name| SavedElsewhere {
            name: name.clone(),
            server: String::from(server),
            locked,
        })
    };
    sources(app, here, with_here).into_iter().flat_map(each).collect()
}

/// Seals `saved`, kept on `from`, to the key the card `request` mints on the
/// machine the value is for, under the `name` the card asked for, and hands
/// `land` what to answer the card with. The value never reaches this app.
///
/// A stopped sandbox wakes first.
pub fn seal_from(
    app: &mut App,
    session: &str,
    request: &str,
    name: &str,
    from: &str,
    saved: &str,
    land: impl FnOnce(&mut App, Result<Sealed, String>, &mut Tx) + Send + 'static,
) {
    let to = server_of_session(app, session);
    let args = json!({ "sessionId": session, "requestId": request });
    let (request_id, from) = (request.to_string(), from.to_string());
    let (name, saved) = (name.to_string(), saved.to_string());
    let awake = app.cloud.wake_if_asleep(&to);
    app.wait(awake, move |app, awake, tx| {
        if let Err(e) = awake {
            return land(app, Err(e.text), tx);
        }
        machines::call(app, &to, "secret_delivery_key", args, move |app, reply, tx| {
            let key = match reply {
                Ok(key) => key,
                Err(e) => return land(app, Err(error_text(&e)), tx),
            };
            let args = json!({ "name": saved, "publicKey": key, "asked": name });
            let at = from.clone();
            machines::call(app, &at, "seal_secret_for", args, move |app, reply, tx| {
                let machine = machine_label(app, &from);
                let sealed = match reply {
                    Ok(sealed) => Ok(Sealed {
                        request_id,
                        sealed,
                        machine,
                    }),
                    // The keeping machine says "that machine"; the reader knows it by name.
                    Err(e) => Err(error_text(&e).replacen("that machine", &machine, 1)),
                };
                land(app, sealed, tx);
            });
        });
    });
}

/// A machine as the card's Use from names it: the Mac by kind, any other by
/// its name in the server list.
pub fn machine_label(app: &App, server: &str) -> String {
    match server {
        LOCAL if cfg!(target_os = "macos") => "Mac".into(),
        LOCAL => "this machine".into(),
        _ => machine_name(app, server),
    }
}
