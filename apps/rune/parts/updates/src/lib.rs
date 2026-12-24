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
use ui_base::{Action, App, Part, Place, radius};
use ui_updates::changelog::{self, Announcement};
use ui_updates::{server_update, updater};

pub struct Updates;

/// The quit question's drawing. A part of its own, to stand last in the registry:
/// under a break it would never be seen, and the next quit would go unasked.
pub struct QuitQuestion;

impl Part for QuitQuestion {
    fn id(&self) -> &'static str {
        "quit"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        if let Place::Overlay = place {
            quit::dialog(app);
        }
        None
    }
}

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
            Place::SidebarFoot => row::view(app, app.rail()),
            Place::RailFoot => match shown(app) {
                Some(Announcement::Card { release, .. }) => card::rail(app, release),
                _ => None,
            },
            Place::Overlay => {
                let corner = overlay(app);
                // Last, so the question stands over What's New.
                servers::dialog(app);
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

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::Merged => {
                ui_updates::star::note_merge(app);
                // Others may count the same merge.
                return false;
            }
            Action::Quit => {
                tx.animated();
                return quit::ask(app);
            }
            Action::CheckForUpdates => updater::check(app, true),
            Action::CheckUpdates { by_hand } => updater::check(app, *by_hand),
            Action::InstallUpdate if !updater::blocked(app) => server_update::request_install(app),
            Action::InstallUpdate => {}
            _ => return false,
        }
        true
    }
}

/// Puts What's New up, and starts its videos.
pub fn announce(app: &mut App, found: Announcement, tx: &mut Tx) {
    media::play(app, &found);
    tx.animated();
    app.part_mut::<WhatsNew>().0 = Some(found);
}

/// Every way out of What's New is one answer: seen, all of it.
fn close_whats_new(app: &mut App) {
    if let Some(shown) = app.part_mut::<WhatsNew>().0.take() {
        changelog::mark_seen(app, shown.seen());
    }
    app.menu = app.menu.take().filter(|m| m.id != card::RAIL);
    media::stop(app);
}

fn view_changelog(app: &mut App, tx: &mut Tx) {
    close_whats_new(app);
    app.act(Action::OpenSettings("changelog"), tx);
}

fn shown(app: &App) -> Option<&Announcement> {
    app.part::<WhatsNew>()?.0.as_ref()
}

fn overlay(app: &App) -> Option<El> {
    match shown(app) {
        Some(Announcement::Card { release, .. }) if !app.rail() => {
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
