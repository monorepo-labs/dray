//! The app's and servers' updates, What's New, the star card and the quit
//! question. What other screens read or drive is in `ui-updates`; here is what
//! this part draws.

pub mod card;
mod faces;
mod media;
pub mod page;
mod quit;
pub mod row;
mod servers;
pub mod star;
mod stripes;

use rune::{El, Transition, Tx, el};
use ui_base::kit::{animate_in, popover_surface, shadows};
use ui_base::{Action, App, Part, Place, radius, shell};
use ui_updates::changelog::{self, Announcement};
use ui_updates::{quit as quitting, updater};

pub struct Updates;

/// What's New, until the reader has dealt with it.
#[derive(Default)]
pub struct WhatsNew(pub Option<Announcement>);

impl Part for Updates {
    fn id(&self) -> &'static str {
        "updates"
    }

    fn init(&self, app: &mut App) {
        changelog::mark_fresh_install(app);
        updater::start(app);
        changelog::check(app, announce, &mut Tx::default());
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::SidebarFoot => foot(app, in_rail(app)),
            Place::Overlay => {
                let corner = overlay(app);
                // Last, so the questions stand over What's New.
                servers::dialog(app);
                quit::dialog(app);
                corner
            }
            _ => None,
        }
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        if focused {
            updater::focused(app);
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if *action == Action::Merged {
            ui_updates::star::note_merge(app);
        }
        // Others may count the same merge.
        false
    }

    fn quit(&self, app: &mut App, tx: &mut Tx) -> bool {
        tx.animated();
        quitting::requested(app)
    }
}

/// Puts What's New up, and starts its pictures.
pub fn announce(app: &mut App, found: Announcement, tx: &mut Tx) {
    for url in media::wanted(&found) {
        media::load(app, url);
    }
    tx.animated();
    app.part_mut::<WhatsNew>().0 = Some(found);
}

/// Every way out of What's New is one answer: seen, all of it.
fn close_whats_new(app: &mut App) {
    if let Some(shown) = app.part_mut::<WhatsNew>().0.take() {
        changelog::mark_seen(app, shown.seen());
    }
    app.menu = app.menu.take().filter(|m| m.id != card::RAIL);
    media::forget(app);
}

fn view_changelog(app: &mut App, tx: &mut Tx) {
    close_whats_new(app);
    app.act(Action::OpenSettings("changelog"), tx);
}

fn shown(app: &App) -> Option<&Announcement> {
    app.part::<WhatsNew>()?.0.as_ref()
}

/// Whether the sidebar is its icon rail. The rail itself is the `shell` part's
/// to draw; nothing is narrower than the sidebar's least width until it does.
fn in_rail(app: &App) -> bool {
    app.sidebar_width().is_some_and(|w| w < shell::SIDEBAR_MIN)
}

/// The sidebar's foot: the update row, and in the rail the button What's New
/// waits behind.
pub fn foot(app: &App, rail: bool) -> Option<El> {
    let row = row::view(app, rail);
    let Some(Announcement::Card { release, .. }) = shown(app).filter(|_| rail) else {
        return row;
    };
    Some(rune::col().w_full().children(row).children(card::rail(app, release)))
}

fn overlay(app: &App) -> Option<El> {
    match shown(app) {
        Some(Announcement::Card { release, .. }) if !in_rail(app) => {
            card::view(app, release).map(|e| in_corner(app, "whats-new", e))
        }
        Some(Announcement::Card { .. }) => None,
        Some(Announcement::Highlights { highlights, .. }) => {
            page::float(app, highlights);
            None
        }
        // The same corner, so it waits for that card to go.
        None => star::view(app).map(|e| in_corner(app, "star", e)),
    }
}

/// A floating card's surface: `rounded-lg bg-popover shadow-(--shadow-ring)`.
fn surface(app: &App, e: El) -> El {
    let look = app.look();
    let inside = popover_surface(look, e)
        .radius(radius::LG)
        .clip_rounded(radius::LG)
        .color(look.var("--popover-foreground"));
    // Outside the clip, which would take the ring with it.
    shadows(el().child(inside), look.shadow("--shadow-ring"))
        .shadow_outside()
        .radius(radius::LG)
}

fn in_corner(_: &App, key: &str, e: El) -> El {
    let rise = Transition::opacity().combined(Transition::offset(0.0, 8.0));
    let e = e.key(format!("corner/{key}")).pin(Some(12.0), None, None, Some(12.0));
    animate_in(e, rise)
}
