//! Which repository a bot's `#` lists: its folder has no remote of its own.

use rune::{Align, Cursor, El, ScrollSpec, Side, Transition, col, icon, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{SHADOW_MD, shadows};
use ui_base::{App, Typing, Value, fade, radius, type_};

use crate::menu::{self, Token};
use crate::owed::trackers;
use crate::{Composer, Held, listing};

const PICKS: &str = "ade.botMentionRepo";
const PAGE_PICK: &str = "ade.issueRepo";

/// The bot's repository: its last pick, the issues page's, or the first there
/// is. `None` until the list has been read, unless one was picked.
pub fn picked(app: &App, folder: &str) -> Option<Option<String>> {
    let kept = app.prefs.get(PICKS).and_then(|p| p.get(folder)?.as_str());
    let Some(repos) = app.part::<Held>().and_then(|h| h.bot_repos.as_ref()) else {
        return kept.map(|r| Some(r.into()));
    };
    let listed = |r: &&str| repos.iter().any(|repo| repo == r);
    let page = app.prefs.str(PAGE_PICK);
    let pick = kept.filter(listed).or(page.filter(listed));
    Some(pick.or(repos.first().map(String::as_str)).map(String::from))
}

fn pick(app: &mut App, at: &Composer, folder: &str, repo: &str, tx: &mut rune::Tx) {
    let mut picks = app
        .prefs
        .get(PICKS)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    picks.insert(folder.into(), repo.into());
    app.prefs.set(PICKS, picks);
    app.part_mut::<Held>().typed(at).repo_menu = None;
    listing::sync_all(app, tx);
}

/// The bot's folder, where that composer's menu carries the chip.
fn shown<'a>(app: &App, typing: &'a Typing, token: Option<&Token>) -> Option<&'a str> {
    let folder = listing::bots_folder(app, typing)?;
    let held = app.part::<Held>()?;
    // A repository means nothing to the other trackers' lists.
    let ours = listing::lists_prs(app) || held.trackers.effective(trackers::pick(app)) == "github";
    let any = held.bot_repos.as_ref().is_some_and(|r| !r.is_empty());
    (ours && any && matches!(token, Some(Token::Issue(_)))).then_some(folder)
}

/// Shuts the repository menu where the chip it hangs off has gone.
pub fn follow(app: &mut App, at: &Composer) {
    let gone = {
        let Some(typed) = app.part::<Held>().and_then(|h| h.at(at)) else {
            return;
        };
        shown(app, &typed.typing, typed.token.as_ref()).is_none() || menu::open(app, at).is_none()
    };
    if gone {
        app.part_mut::<Held>().typed(at).repo_menu = None;
    }
}

/// The chip, and its menu floated over the window while it is open.
pub fn chip(app: &App, at: &Composer) -> Option<El> {
    let typed = app.part::<Held>()?.at(at)?;
    let folder = shown(app, &typed.typing, typed.token.as_ref())?;
    let look = app.look();
    let c = &look.c;
    let repo = picked(app, folder).flatten();
    let name = match &repo {
        Some(repo) => repo.split_once('/').map_or(repo.as_str(), |(_, name)| name),
        None => "Choose a repository",
    };
    let chip = row()
        .key("mentions/repo")
        .drawn_rect_into(&typed.chip.0)
        .role("button")
        .label(name)
        .expanded(typed.repo_menu.is_some())
        .focusable(false)
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .gap(4.0)
        .px(10.0)
        .py(4.0)
        .items_center()
        .radius(999.0);
    let (chip, ink, lit) = match repo {
        Some(_) => {
            let ink = look.var("--sidebar-accent-foreground");
            (chip.fill(look.var("--sidebar-accent")), ink, ink)
        }
        None => (chip.hover_group(), c.muted_foreground, c.foreground),
    };
    let inked = |e: El| e.color(ink).group_color(lit);
    let own = at.clone();
    let chip = chip
        .child(inked(icon(&dray::GIT_HUB, 14.0)))
        .child(inked(text(name).font(type_::UI).truncate().max_w(160.0)))
        .child(inked(icon(&lucide::CHEVRON_DOWN, 12.0)).opacity(0.6))
        .on_press(move |app: &mut App| {
            let typed = app.part_mut::<Held>().typed(&own);
            typed.repo_menu = match typed.repo_menu {
                None => Some(typed.chip.0.get()),
                Some(_) => None,
            };
        });
    if let Some(anchor) = typed.repo_menu {
        let repos = app.part::<Held>()?.bot_repos.as_deref().unwrap_or_default();
        float(app, at, folder, repos, repo.as_deref(), anchor);
    }
    Some(chip)
}

const GAP: f32 = 4.0;
const EDGE: f32 = 8.0;

/// Below the chip, unless there is little room there and more above. A press
/// elsewhere leaves it, as React's does.
fn float(app: &App, at: &Composer, folder: &str, repos: &[String], picked: Option<&str>, anchor: [f32; 4]) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let inked = |e: El| e.color(ink).group_color(look.var("--accent-foreground"));
    let [_, y, _, h] = anchor;
    let below = app.window.get().size.1 - (y + h) - GAP - EDGE;
    let above = y - GAP - EDGE;
    let (side, room) = match below >= above.min(240.0) {
        true => (Side::Bottom, below),
        false => (Side::Top, above),
    };
    let option = |(i, repo): (usize, &String)| {
        let on = Some(repo.as_str()) == picked;
        let (at, folder, own) = (at.clone(), folder.to_string(), repo.clone());
        row()
            .key(format!("mentions/repo/{i}"))
            .role("menuitemradio")
            .checked(on)
            .focusable(false)
            .preserve_focus_on_press(true)
            .cursor(Cursor::Pointer)
            .w_full()
            .py(4.0)
            .pl(6.0)
            .pr(32.0)
            .items_center()
            .radius(radius::MD)
            .hover_group()
            .hover_fill(look.var("--accent"))
            .child(inked(text(repo.clone()).font(TEXT_SM).wrap().shrink()))
            .children(on.then(|| {
                row()
                    .pin(None, Some(0.0), Some(8.0), Some(0.0))
                    .items_center()
                    .child(inked(icon(&lucide::CHECK, 16.0)))
            }))
            .on_press(move |app: &mut App, tx: &mut rune::Tx| pick(app, &at, &folder, &own, tx))
    };
    let list = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .padding(4.0)
        .scroll(ScrollSpec::default())
        .focusable(false)
        .preserve_focus_on_press(true)
        .child(
            row().px(6.0).py(4.0).child(
                text("Repository")
                    .font(type_::medium(type_::XS))
                    .color(c.muted_foreground),
            ),
        )
        .children(repos.iter().enumerate().map(option));
    let list = col()
        .key("mentions/repo-menu")
        .role("menu")
        .label("Repository")
        .w(256.0)
        .max_h(room.max(0.0))
        .preserve_focus_on_press(true)
        .child(look.scroll_box("mentions/repo-list", list))
        .radius(radius::LG)
        .outline(1.0, 0.0, fade(c.foreground, 0.1))
        .fill(c.popover)
        .transition(Transition::opacity());
    let list = match c.popover.a < 1.0 {
        true => list.backdrop_blur(24.0),
        false => list,
    };
    let list = shadows(list, SHADOW_MD).anchored_rect(anchor, side, Align::Start, GAP);
    app.float(|layer| layer.push(list.anchored_flip(false)));
}

/// Tailwind's `text-sm`.
const TEXT_SM: rune::TextStyle = rune::TextStyle {
    line_height: 20.0,
    ..rune::TextStyle::new(14.0, 400.0)
};
