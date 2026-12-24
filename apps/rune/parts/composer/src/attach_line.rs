//! Under the new task's box while the picked machine lacks the project: that a
//! send adds it there, the clone while it runs, or why that machine's GitHub
//! can't reach the repo, with its sign-in (`AttachLine.tsx`).

use rune::{El, Tx, row, text};
use ui_base::kit::{Button, Size, Variant, spinner};
use ui_base::store::place::{attach_remote, server_of};
use ui_base::{App, Start, error_text, fade, json, type_};
use ui_prs::RepoAccess;
use ui_signin::{SignInAgent, dialog};

use crate::state::{Key, state};

const DIALOG: &str = "composer/gh";

/// The pick, where it stands for a machine without the project.
fn pick<'a>(app: &'a App, key: &Key) -> Option<&'a str> {
    if key.as_deref().is_some_and(|id| app.store.session(id).is_some()) {
        return None;
    }
    let path = app.part::<Start>()?.project.as_deref()?;
    attach_remote(path).map(|_| path)
}

fn access<'a>(app: &'a App, pick: &str) -> Option<&'a RepoAccess> {
    ui_prs::repo_access(app, server_of(pick), ui_prs::attach_slug(pick)?)
}

/// Whether that machine would refuse the clone.
pub fn blocks(app: &App, key: &Key) -> bool {
    pick(app, key).is_some_and(|pick| ui_prs::blocks_clone(access(app, pick)))
}

/// Asks what the line says of a pick once, as it comes on screen.
pub fn follow(app: &mut App, tx: &mut Tx) {
    let on = crate::state::current(app).and_then(|key| pick(app, &key).map(String::from));
    if state(app).attaching == on {
        return;
    }
    let state = state(app);
    state.attaching.clone_from(&on);
    state.install_failed = None;
    if let Some(pick) = on {
        ask(app, &pick, false, tx);
    }
}

fn ask(app: &mut App, pick: &str, again: bool, tx: &mut Tx) {
    if let Some(slug) = ui_prs::attach_slug(pick) {
        ui_prs::ask_repo_access(app, server_of(pick), slug, again, tx, |_, _, _| {});
    }
}

pub fn draw(app: &App, key: &Key) -> Option<El> {
    let pick = pick(app, key)?;
    let slug = ui_prs::attach_slug(pick)?;
    let look = app.look();
    let machine = app.cloud.server_name(server_of(pick));
    let remote = attach_remote(pick);
    let project = app.store.projects.iter().find(|p| p.remote.as_deref() == remote);
    let name = project.map_or("the project", |p| &p.name);

    let line = |strong: bool| {
        let line = row()
            .key("composer/attach-line")
            .w_full()
            .min_w(0.0)
            .items_center()
            .gap(4.0);
        let ink = look.c.muted_foreground;
        let ink = if strong { ink } else { fade(ink, 0.6) };
        move |words: String| line.child(text(words).font(type_::UI).color(ink).min_w(0.0).shrink().truncate())
    };
    if app.store.cloning.as_deref() == Some(pick) {
        let line = line(false)(format!("Adding {name} to {machine}…"));
        return Some(
            row()
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(4.0)
                .child(spinner(12.0, fade(look.c.muted_foreground, 0.6)).shrink_by(0.0))
                .child(line),
        );
    }
    let access = access(app, pick).filter(|a| ui_prs::blocks_clone(Some(a)));
    let Some(access) = access else {
        return Some(line(false)(format!("Sending adds {name} to {machine}")));
    };
    let held = crate::state::of(app);
    let failed = held.and_then(|s| s.install_failed.clone());
    let installing = held.is_some_and(|s| s.installing);
    let no_cli = matches!(access, RepoAccess::NoCli);
    let says = match access {
        _ if failed.is_some() => format!("Couldn't install GitHub CLI on {machine}"),
        RepoAccess::NoCli => format!("{machine} has no GitHub CLI"),
        RepoAccess::NotAuthenticated => format!("GitHub isn't signed in on {machine}"),
        _ => format!("{machine}'s GitHub can't reach {slug}"),
    };
    let label = match (no_cli, installing) {
        (true, true) => "Installing…",
        (true, false) => "Install GitHub CLI",
        (false, _) => "Sign in to GitHub",
    };
    let mut button = Button::new("composer/attach-fix")
        .label(label)
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .disabled(installing);
    if installing {
        button = button.leading(spinner(12.0, look.c.foreground));
    }
    let of = pick.to_string();
    // Out of the row's height, so the row holds still as lines trade places.
    let button = button
        .build(look)
        .my(-4.0)
        .shrink_by(0.0)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            if no_cli {
                install(app, of.clone())
            } else {
                sign_in(app, of.clone(), tx)
            }
        });
    let line = line(true)(says).child(button);
    Some(match failed {
        Some(why) => line.help(why),
        None => line,
    })
}

fn install(app: &mut App, pick: String) {
    let state = state(app);
    (state.installing, state.install_failed) = (true, None);
    let server = server_of(&pick).to_string();
    app.call_to(Some(&server), "install_gh", json!({}), move |app, reply, tx| {
        let state = crate::state::state(app);
        state.installing = false;
        state.install_failed = match reply {
            Ok(found) if found == true => None,
            Ok(_) => Some("Install found no gh".into()),
            Err(e) => Some(error_text(&e)),
        };
        ask(app, &pick, true, tx);
    });
}

fn sign_in(app: &mut App, pick: String, _: &mut Tx) {
    let server = server_of(&pick).to_string();
    dialog::open(app, DIALOG, &server, SignInAgent::Gh, move |app, _, _, tx| {
        ask(app, &pick, true, tx)
    });
}

pub fn float(app: &App) {
    dialog::float(app, DIALOG);
}
