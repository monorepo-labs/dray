//! Each menu's rows.

use dray_core::store::SessionIndexItem;
use rune::{Color, El, PointerEvent, TextStyle, Tx, icon, row, text};
use ui_base::faces::{Avatar, Mood, bot_face};
use ui_base::icons::{Ink, PrMark, file_icon, lucide, tracker_icon};
use ui_base::kit::kbd;
use ui_base::theme::Theme;
use ui_base::{App, Shortcut, fade, keycaps, type_};
use ui_issues::{priority_icon, state_icon, tracker_of_id};
use ui_text::session_tag::ambiguous_titles;

use crate::menu::{self, Menu, Rows};
use crate::owed::picker::{Group, Picker, Row};
use crate::owed::segmented::segmented;
use crate::owed::tags::short_identifier;
use crate::owed::trackers;
use crate::{Composer, Held, listing, repo_menu};

const MEDIUM: TextStyle = type_::medium(type_::UI);
/// Numbers that keep their columns down the list.
const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..MEDIUM
};

/// The menu over that composer, `None` while none is open.
pub fn draw<'a>(app: &'a App, at: &Composer) -> Option<El> {
    let menu = menu::open(app, at)?;
    let look = app.look();
    let Menu {
        rows,
        active,
        loading,
        note,
    } = menu;
    let issue = matches!(rows, Rows::Issues(_) | Rows::Prs(_));
    let one = |rows| vec![Group { label: None, rows }];
    let (label, groups) = match rows {
        Rows::Commands(groups) => {
            fn group<'a>(look: &'a Theme, g: ui_text::slash::CommandGroup<'a>) -> Group<'a> {
                let row = |c| boxed(move |ink| command(look, c, ink));
                Group {
                    label: g.label,
                    rows: g.items.into_iter().map(row).collect(),
                }
            }
            ("Slash commands", groups.into_iter().map(|g| group(look, g)).collect())
        }
        Rows::Files(rows) => (
            "Files",
            one(rows.iter().map(|f| boxed(move |ink| file(look, f, ink))).collect()),
        ),
        Rows::Bots(rows) => (
            "Bots",
            one(rows.into_iter().map(|b| boxed(move |ink| bot(look, b, ink))).collect()),
        ),
        Rows::Tasks { rows, faces } => {
            let twins = ambiguous_titles(rows.iter().copied());
            let task = |s: &'a SessionIndexItem| {
                let branch = branch_of(s).filter(|_| twins.contains(s.title.as_str()));
                boxed(move |ink| task(look, s, faces, branch, ink))
            };
            ("Tasks", one(rows.into_iter().map(task).collect()))
        }
        Rows::Issues(rows) => {
            let check = check(app, at);
            let trackers = &app.part::<Held>()?.trackers;
            let row = |i: &'a dray_core::issues::Issue| {
                let priority = trackers.has_priority(trackers::id_of(&i.tracker));
                let priority = priority.then(|| priority_icon(look, i.priority));
                let trailing = priority.into_iter().chain(check(&i.identifier)).collect();
                let mark = state_icon(look, i.state.kind, Some(&i.state.color), Some(&i.state.name));
                boxed(move |ink| numbered(look, mark, short_identifier(&i.identifier), &i.title, trailing, ink))
            };
            ("Issues", one(rows.iter().map(row).collect()))
        }
        Rows::Prs(rows) => {
            let check = check(app, at);
            let row = |(pr, id): (&'a dray_core::github::PrMark, String)| {
                let title = pr.listing.as_ref().map_or("", |l| &l.title);
                let trailing = check(&id).into_iter().collect();
                boxed(move |ink| {
                    numbered(
                        look,
                        PrMark::of(pr).icon(look, 14.0, 2.0),
                        &format!("#{}", pr.number),
                        title,
                        trailing,
                        ink,
                    )
                })
            };
            ("Pull requests", one(rows.into_iter().map(row).collect()))
        }
    };
    let picker = Picker {
        look,
        key: menu::list_key(at),
        label,
        groups,
        active,
        // An open draft has a key of its own, on the same page. A bot that speaks
        // first has a chat there, its composer at the foot.
        bare: app.nav.page.is_new() && app.welcome_bot().is_none(),
        loading,
        note,
        header: issue.then(|| header(app, at)),
        add_another: issue,
    };
    Some(picker.build(|index, option| wire(at, index, option)))
}

fn wire(at: &Composer, index: usize, option: El) -> El {
    let (hovered, pressed) = (at.clone(), at.clone());
    option
        .preserve_focus_on_press(true)
        .on_pointer_move_local(move |app: &mut App, e: PointerEvent, tx: &mut Tx| {
            // Scrolling slides another row under a still pointer, and is told
            // as a move. Taken for one, it would undo the arrow that scrolled.
            let typed = app.part_mut::<Held>().typed(&hovered);
            let here = Some((e.window_x, e.window_y));
            if typed.pointer != here {
                typed.pointer = here;
                menu::set_active(app, &hovered, index, tx);
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let mods = tx.mods();
            menu::pick(app, &pressed, index, mods.cmd || mods.ctrl, tx);
        })
}

fn boxed<'a>(row: impl FnOnce(Color) -> Vec<El> + 'a) -> Row<'a> {
    Box::new(row)
}

fn muted(look: &Theme, words: &str) -> El {
    text(words.to_string())
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .truncate()
        .shrink()
}

fn command(look: &Theme, c: &ui_text::slash::SlashCommand, ink: Color) -> Vec<El> {
    let faint = fade(look.c.muted_foreground, 0.6);
    let hint = Some(c.argument_hint.as_str()).filter(|h| !h.is_empty());
    let about = Some(c.description.as_str()).filter(|d| !d.is_empty());
    let mut row = vec![text(format!("/{}", c.name)).font(MEDIUM).color(ink)];
    row.extend(hint.map(|h| text(h.to_string()).font(type_::UI).color(faint)));
    row.extend(about.map(|d| muted(look, d)));
    row
}

fn file(look: &Theme, f: &listing::FileRow, ink: Color) -> Vec<El> {
    let mut row = vec![
        file_icon(&f.path, false, 14.0),
        text(f.name.clone()).font(MEDIUM).color(ink),
    ];
    row.extend((!f.dir.is_empty()).then(|| muted(look, &f.dir)));
    row
}

fn bot(look: &Theme, b: &dray_core::bots::Bot, ink: Color) -> Vec<El> {
    let avatar = match &b.avatar {
        Some(a) => Avatar {
            shape: a.shape.clone(),
            hue: a.hue as f32,
            colour: a.colour.clone(),
        },
        None => Avatar::seeded(&b.id),
    };
    vec![
        bot_face(look, &avatar, 16.0, Mood::Idle),
        text(b.name.clone()).font(type_::UI).color(ink).truncate().shrink(),
    ]
}

fn branch_of(s: &SessionIndexItem) -> Option<&String> {
    s.worktree_name.as_ref().or(s.branch.as_ref())
}

/// `branch` tells two goes at one task apart.
fn task(look: &Theme, s: &SessionIndexItem, faces: bool, branch: Option<&String>, ink: Color) -> Vec<El> {
    let face = || bot_face(look, &Avatar::seeded(&s.session_id), 16.0, Mood::Idle);
    let mut row: Vec<El> = faces.then(face).into_iter().collect();
    row.push(
        text(s.title.clone())
            .font(type_::UI)
            .color(ink)
            .truncate()
            .shrink()
            .grow(1.0),
    );
    if let Some(branch) = branch {
        let branch = text(branch.clone()).font(type_::UI);
        row.push(branch.color(look.c.muted_foreground));
    }
    row
}

/// An issue or a pull request.
fn numbered(look: &Theme, mark: El, number: &str, title: &str, trailing: Vec<El>, ink: Color) -> Vec<El> {
    vec![
        mark,
        text(number.to_string()).font(TABULAR).color(ink),
        muted(look, title).grow(1.0),
        row().gap(8.0).items_center().children(trailing),
    ]
}

/// The check on what the prompt already tags. Once anything is tagged every row
/// holds the room for one, so the column stays a column.
fn check<'a>(app: &'a App, at: &Composer) -> impl Fn(&str) -> Option<El> + 'a {
    let tagged = menu::tagged(app, at);
    move |identifier| {
        let slot = || row().size(14.0, 14.0);
        let mark = || {
            icon(&lucide::CHECK, 14.0)
                .color(app.look().c.muted_foreground)
                .role("img")
                .label("Tagged")
        };
        match tagged.contains(&identifier.to_lowercase()) {
            true => Some(mark()),
            false => (!tagged.is_empty()).then(slot),
        }
    }
}

/// The `#` menu's switch, its chord, and whose list it is.
fn header(app: &App, at: &Composer) -> El {
    let look = app.look();
    let prs = listing::lists_prs(app);
    let word = |w: &str| (w.to_string(), text(w).font(type_::UI));
    let kinds = vec![word("Issues"), word("PRs")];
    let key = |name: &str| format!("{}/{name}", menu::list_key(at));
    let kind = segmented(look, &key("kind"), "List", kinds, prs as usize, |i, e| {
        e.on_press(move |app: &mut App, tx: &mut Tx| listing::set_lists_prs(app, i == 1, tx))
    });
    let caps = keycaps(app, Shortcut::MentionKind);
    let caps = (!caps.is_empty()).then(|| row().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))));
    let trackers = (!prs).then(|| chips(app, &key("tracker"))).flatten();
    row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(kind)
        .children(caps)
        .children(repo_menu::chip(app, at))
        .children(trackers.map(|chips| row().grow(1.0).justify_end().child(chips)))
}

/// One chip per tracker signed in, where there is a choice.
fn chips(app: &App, key: &str) -> Option<El> {
    let trackers = &app.part::<Held>()?.trackers;
    let ids: Vec<String> = trackers.connected().into_iter().map(String::from).collect();
    if ids.len() < 2 {
        return None;
    }
    let on = trackers.effective(trackers::pick(app));
    let at = ids.iter().position(|id| *id == on).unwrap_or_default();
    let c = &app.look().c;
    let options = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let quiet = if i == at { c.foreground } else { c.muted_foreground };
            let picture = trackers.plugin(id).and_then(|p| p.icon.as_deref());
            let (name, ink) = (trackers.name(id), Ink::lit(quiet, c.foreground));
            let mark = tracker_icon(tracker_of_id(id), Some(&name), picture, 14.0, ink);
            (name, mark)
        })
        .collect();
    Some(segmented(app.look(), key, "Tracker", options, at, |i, e| {
        let id = ids[i].clone();
        e.on_press(move |app: &mut App, tx: &mut Tx| {
            trackers::set_pick(app, &id);
            listing::sync_all(app, tx);
        })
    }))
}
