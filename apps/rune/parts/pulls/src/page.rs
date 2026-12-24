//! `PullsView.tsx`: the filters, the search and the sections. It picks; the
//! pane beside it draws the picked one.

use std::collections::BTreeSet;

use rune::{Cursor, El, Key, KeyEvent, LoopSpec, ScrollSpec, Side, Tx, col, el, icon, row, text};
use ui_base::dray_core::github::PrChecksState;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::{PrMark, checks_running, dray, lucide};
use ui_base::kit::{At, Button, Entry, Item, Menu, Size, Tip, Variant, focus_ring, group_header, grow};
use ui_base::store::time::relative;
use ui_base::{Action, App, Shortcut, Value, faces, fade, hint, type_};

use crate::data::{self, Listing};
use crate::inbox::{
    InboxRow, People, SECTIONS, Section, gh_slug, inbox_section, matches_pull_search, owner_of, row_repo_name,
    shown_pulls_errors,
};
use crate::lists::{self, FIGURES, counts, task_chip};
use crate::missing::missing;
use crate::prs::{Unavailable, merge_request_project};
use crate::{State, overflowed, reads, state};
use ui_prs::one_line;

pub use crate::lists::select_search;

const SCOPES: &str = "pulls/scopes";
const OWNERS: &str = "pulls/owners";
const REPOS: &str = "pulls/repos";
pub const LIST: &str = "pulls/list";

/// The columns a row gains as the list widens (`@sm`, `@md`, `@lg`).
const SM: f32 = 384.0;
const MD: f32 = 448.0;
const LG: f32 = 512.0;

/// The page. Its pane is `Place::Detail`, in the window's right panel.
pub fn page(app: &App) -> El {
    row()
        .key("pulls")
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_mount(|app: &mut App, _| reads::opened(app))
        .on_unmount(|app: &mut App, _| {
            reads::closed(app);
            let state = app.part_mut::<State>();
            state.back_to = Some(state.scrolled.get());
        })
        .child(col().key("pulls/main").h_full().grow(1.0).min_w(0.0).child(list(app)))
}

/// The rows left once every filter has had its say, by section.
fn sections(app: &App, listing: &Listing) -> Vec<(Section, &'static str, Vec<InboxRow>)> {
    let owner = data::owner(app).map(str::to_lowercase);
    let repo = shown_repo(app, &repos(listing));
    let query = &state(app).query;
    let shown = |row: &&InboxRow| {
        let name = row_repo_name(row);
        owner.as_ref().is_none_or(|o| owner_of(&name).to_lowercase() == *o)
            && repo.as_ref().is_none_or(|r| name == *r)
            && matches_pull_search(row, query)
    };
    let rows: Vec<_> = listing.rows.iter().filter(shown).collect();
    let of = |section| {
        let own = rows.iter().filter(|r| inbox_section(&r.mark) == section);
        own.map(|r| (*r).clone()).collect::<Vec<_>>()
    };
    let all = SECTIONS.iter().map(|(section, label)| (*section, *label, of(*section)));
    all.filter(|(_, _, rows)| !rows.is_empty()).collect()
}

/// Every repo on offer. One whose read failed is too, so picking it can say why
/// it is empty.
fn repos(listing: &Listing) -> Vec<String> {
    let mut named: BTreeSet<String> = listing.rows.iter().map(row_repo_name).collect();
    let known: BTreeSet<String> = named.iter().map(|n| gh_slug(n)).collect();
    let failed = listing.errors.iter().filter_map(|e| e.repo.clone());
    named.extend(failed.filter(|r| !known.contains(&gh_slug(r))));
    named.into_iter().collect()
}

/// The picked repo, while the list still offers it. One from another scope reads
/// as off rather than hiding everything behind a name not listed.
fn shown_repo(app: &App, repos: &[String]) -> Option<String> {
    let stored = app.prefs.str(data::REPO)?;
    repos.iter().find(|r| *r == stored).cloned()
}

/// Opens the pane on `row`, or shuts it if it is there already.
pub fn toggle(app: &mut App, row: &InboxRow) {
    let open = data::listing(app).picked.is_some_and(|p| p.mark.url == row.mark.url);
    reads::pick(app, (!open).then(|| row.clone()));
}

/// The panel's shortcut: shuts the pane, or opens it on the one last open, else
/// the first on screen.
pub fn toggle_pane(app: &mut App) {
    let listing = data::listing(app);
    if listing.missing.is_some() {
        return;
    }
    if listing.picked.is_some() {
        return reads::pick(app, None);
    }
    let sections = sections(app, &listing);
    let mut rows = sections.iter().flat_map(|(_, _, rows)| rows);
    let cursor = state(app).cursor.as_ref().map(|c| c.mark.url.clone());
    let last = rows.clone().find(|r| Some(&r.mark.url) == cursor.as_ref());
    let row = last.or_else(|| rows.next()).cloned();
    reads::pick(app, row);
}

/// A filter that changes what is listed also shuts the pane.
fn refilter(app: &mut App, key: &str, to: impl Into<Value>) {
    app.prefs.set(key, to);
    reads::pick(app, None);
    reads::sync(app);
}

fn list(app: &App) -> El {
    let scrolled = state(app).scrolled.clone();
    let listing = data::listing(app);
    let column = col().w_full().h_full().min_h(0.0).instant_changes();
    if let Some((error, cwd)) = &listing.missing {
        return column.child(missing(app, error, cwd, listing.loading).key("pulls/missing"));
    }
    let look = app.look();
    let c = &look.c;
    let names = repos(&listing);
    let repo = shown_repo(app, &names);
    let offline = (!listing.offline.is_empty()).then(|| {
        let are = if listing.offline.len() == 1 { "is" } else { "are" };
        let names = listing.offline.join(", ");
        line(
            app,
            format!("{names} {are} offline, so some pull requests may be missing."),
        )
        .key("pulls/offline")
        .pb(8.0)
    });
    let errors = shown_pulls_errors(&listing.errors, repo.as_deref())
        .into_iter()
        .enumerate()
        .map(|(at, e)| {
            let why = match &e.error {
                Unavailable::Other(detail) => detail,
                _ => "could not be read.",
            };
            let words = text(one_line(&format!("{}: {why}", e.name)))
                .font(type_::UI)
                .color(c.destructive)
                .wrap();
            col()
                .key(format!("pulls/error/{at}"))
                .w_full()
                .child(row().w_full().px(12.0).py(8.0).child(words.min_w(0.0).shrink()))
                .child(el().h(1.0).w_full().fill(c.border))
        });
    column
        .child(header(app, &listing, &names, repo.as_deref()).key("pulls/header"))
        .child(lists::search(app).key("pulls/search-row"))
        .children(offline)
        .children(errors)
        .child(
            look.scroll_bar().fill_viewport(
                col()
                    .key(LIST)
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .pb(8.0)
                    .pr(state(app).gutter())
                    .scroll(ScrollSpec::default())
                    .on_layout(|app: &mut App, [_, _, w, _]| app.part_mut::<State>().width = Some(w))
                    .on_scroll_offset(move |at| scrolled.set(at.offset[1]))
                    .on_scroll_offset_state(|app: &mut App, at, tx| {
                        overflowed(&mut app.part_mut::<State>().overflows, at, tx)
                    })
                    .on_mount(|app: &mut App, tx: &mut Tx| {
                        if let Some(y) = app.part_mut::<State>().back_to.take() {
                            tx.scroll_to_y(LIST, y);
                        }
                    })
                    .child(body(app, &listing, repo.is_none() && names.len() > 1)),
            ),
        )
}

fn line(app: &App, words: String) -> El {
    let words = text(words).font(type_::UI).color(app.look().c.muted_foreground).wrap();
    row().w_full().px(12.0).child(words.min_w(0.0).shrink())
}

fn body(app: &App, listing: &Listing, show_repo: bool) -> El {
    if !listing.has_repos {
        let words = "Attach a project with a GitHub or GitLab remote to see its pull requests.";
        return line(app, words.into()).py(16.0);
    }
    if !listing.loaded {
        return line(app, "Reading…".into()).py(8.0);
    }
    let sections = sections(app, listing);
    if sections.is_empty() {
        let query = &state(app).query;
        let words = if listing.rows.is_empty() {
            let space = if data::all_spaces(app) { "" } else { " in this space" };
            format!("No open pull requests{}{space}.", data::people(app).empty())
        } else if query.is_empty() {
            "No pull request matches these filters.".into()
        } else {
            format!("No pull request matches “{query}”.")
        };
        return line(app, words).py(16.0);
    }
    let picked = listing.picked.as_ref().map(|p| p.mark.url.as_str());
    let tasks = data::by_branch(app);
    let draw = |r: &InboxRow| {
        let tasks = data::sessions_in(app, r, &tasks);
        pull_row(app, r, &tasks, show_repo, picked == Some(&r.mark.url))
    };
    col()
        .w_full()
        .gap(6.0)
        .children(sections.iter().map(|(section, label, rows)| {
            let section = *section;
            let open = !state(app).folded.contains(&section);
            let head = group_header(app.look(), &format!("pulls/{label}"), label, Some(rows.len()), open);
            let head = head.on_press(move |app: &mut App| {
                let folded = &mut app.part_mut::<State>().folded;
                if !folded.remove(&section) {
                    folded.insert(section);
                }
            });
            let shown = rows.iter().filter(|_| open);
            col()
                .key(format!("pulls/group/{label}"))
                .w_full()
                .child(head)
                .children(shown.map(draw))
        }))
}

/// One pull request. Reads nothing on hover: the pane's read comes out of a
/// budget every agent shares, so it waits for the click.
fn pull_row(app: &App, row_: &InboxRow, tasks: &[&SessionIndexItem], show_repo: bool, picked: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let accent = look.var("--sidebar-accent");
    let width = state(app).width.map_or(f32::MAX, |w| w - state(app).gutter());
    let InboxRow { mark, listing, .. } = row_;
    let quiet = |words: String| text(words).font(FIGURES).color(c.muted_foreground);

    let name = row_repo_name(row_);
    let repo = (show_repo && width >= MD).then(|| {
        let last = name.rsplit('/').next().unwrap_or(&name).to_string();
        quiet(last).font(type_::UI).max_w(128.0).truncate()
    });
    let read_only = (listing.is_cross_repository && width >= MD)
        .then(|| text("Read only").font(type_::UI).color(fade(c.muted_foreground, 0.5)));
    let running = mark.checks_state == PrChecksState::Running;
    let comments = (listing.comment_count > 0 && width >= SM).then(|| {
        row()
            .gap(4.0)
            .items_center()
            .child(icon(&lucide::MESSAGE_SQUARE, 12.0).color(c.muted_foreground))
            .child(quiet(listing.comment_count.to_string()))
    });
    let counted = (width >= LG).then(|| counts(look, listing.additions as u64, listing.deletions as u64));
    let chip = (width >= MD).then(|| task_chip(app, row_, tasks)).flatten();
    let age = relative(&listing.updated_at, app.now);

    let e = row()
        .key(format!("pulls/row/{}", mark.url))
        .role("button")
        .label(format!("#{} {}", mark.number, listing.title))
        .a11y_selected(picked)
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(PrMark::of(mark).icon(look, 14.0, 2.0))
        .child(quiet(format!("#{}", mark.number)).truncate().w(48.0))
        .child(
            text(listing.title.clone())
                .font(type_::UI)
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(repo)
        .children(read_only)
        .children(running.then(|| checks_running(look, 14.0)))
        .children(comments)
        .children(counted)
        .children(chip)
        .child(faces::person_photo(
            look,
            &listing.author,
            16.0,
            listing.author_avatar.as_deref(),
        ))
        .child(row().w(56.0).justify_end().child(quiet(age)));
    let e = if picked {
        e.fill(accent).no_focus_ring()
    } else {
        let ring = look.var("--sidebar-ring");
        e.hover_fill(fade(accent, 0.5)).focus_ring(2.0, 0.0, ring)
    };
    let (own, picks) = (row_.clone(), row_.clone());
    // Only a click with ⌘ or Ctrl goes to GitHub: from the keyboard it still picks.
    let e = e.on_key(move |app: &mut App, key: &KeyEvent, _: &mut Tx| {
        let presses = key.key == Key::Enter && (key.mods.cmd || key.mods.ctrl);
        if presses {
            toggle(app, &picks);
        }
        presses
    });
    e.on_press(move |app: &mut App, tx: &mut Tx| {
        if tx.mods().cmd || tx.mods().ctrl {
            app.act(Action::OpenUrl(own.mark.url.clone()), tx);
        } else {
            toggle(app, &own);
        }
    })
}

/// What the page is on the left, what narrows it on the right, wrapping rather
/// than squeezing.
fn header(app: &App, listing: &Listing, names: &[String], repo: Option<&str>) -> El {
    let people = People::ALL.into_iter().map(|p| {
        let on = data::people(app) == p;
        pill(app, &format!("pulls/people/{}", p.id()), on)
            .label(p.label())
            .a11y_selected(on)
            .child(pill_text(app, p.label(), on))
            .on_press(move |app: &mut App| refilter(app, data::PEOPLE, p.id()))
    });

    let picked = data::owner(app);
    let mut owners: Vec<String> = Vec::new();
    let met = listing.rows.iter().map(|r| owner_of(&row_repo_name(r)).to_string());
    for owner in state(app).owners.iter().cloned().chain(met) {
        if !owners.contains(&owner) {
            owners.push(owner);
        }
    }
    let any_owner = !owners.is_empty();
    if let Some(own) = picked.filter(|p| !owners.iter().any(|o| o == p)) {
        owners.insert(0, own.into());
    }
    // GitLab's mark is for a pick that names merge requests alone.
    let gitlab = |of: &dyn Fn(&str) -> bool| {
        let mut own = listing.rows.iter().filter(|r| of(&row_repo_name(r))).peekable();
        own.peek().is_some() && own.all(|r| merge_request_project(&r.mark.url).is_some())
    };
    let owner_menu = any_owner.then(|| {
        let on_gitlab = picked.is_some_and(|p| gitlab(&|name| owner_of(name).eq_ignore_ascii_case(p)));
        repo_menu(
            app,
            OWNERS,
            "Owner",
            "All owners",
            &owners,
            picked,
            on_gitlab,
            |app, to| refilter(app, data::OWNER, to),
        )
    });
    let repo_menu = (!names.is_empty()).then(|| {
        let on_gitlab = repo.is_some_and(|r| gitlab(&|name| name == r));
        repo_menu(
            app,
            REPOS,
            "Repository",
            "All repositories",
            names,
            repo,
            on_gitlab,
            |app, to| app.prefs.set(data::REPO, to),
        )
    });

    let narrow = row()
        .gap(6.0)
        .items_center()
        .child(scope_menu(app))
        .children(owner_menu)
        .children(repo_menu)
        .child(refresh_button(app, listing.loading));
    row()
        .w_full()
        .flex_wrap()
        .gap(6.0)
        .px(12.0)
        .pt(12.0)
        .items_center()
        .children(people)
        .child(grow())
        .child(narrow)
}

/// Its glyph turns while reading.
fn refresh_button(app: &App, loading: bool) -> El {
    let key = "pulls/refresh";
    let look = app.look();
    let ink = look.c.muted_foreground;
    let glyph = icon(&lucide::REFRESH_CW, 14.0).color(fade(ink, 0.6)).group_color(ink);
    let glyph = if loading {
        glyph.looping(LoopSpec::rotation(1.0))
    } else {
        glyph
    };
    let button = Button::new(key)
        .name("Refresh")
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .trailing(glyph)
        .build(look)
        .on_press(|app: &mut App| reads::refresh(app));
    let tip = Tip::new("Refresh").keys(hint(app, &[Shortcut::PanelRefresh]));
    app.tip(key, button, tip.side(Side::Left))
}

fn pill(app: &App, key: &str, on: bool) -> El {
    let look = app.look();
    let e = row()
        .key(key)
        .role("button")
        .shrink_by(0.0)
        .gap(4.0)
        .px(10.0)
        .py(4.0)
        .items_center()
        .radius(14.0)
        .cursor(Cursor::Pointer)
        .hover_group();
    let e = if on { e.fill(look.var("--sidebar-accent")) } else { e };
    focus_ring(look, e)
}

fn pill_ink(app: &App, e: El, on: bool) -> El {
    let look = app.look();
    if on {
        e.color(look.var("--sidebar-accent-foreground"))
    } else {
        e.color(look.c.muted_foreground).group_color(look.c.foreground)
    }
}

fn pill_text(app: &App, words: &str, on: bool) -> El {
    pill_ink(app, text(words).font(type_::UI), on)
}

fn chevron(app: &App, on: bool) -> El {
    pill_ink(app, icon(&lucide::CHEVRON_DOWN, 12.0), on).dim(0.6)
}

/// Which spaces' repos the page lists. It always holds a pick, so it names it.
fn scope_menu(app: &App) -> El {
    let all = data::all_spaces(app);
    let open = app.menu(SCOPES).cloned();
    if let Some(open) = &open {
        let item = |label: &str, to: &'static str, on: bool| {
            let item = Item::new(label).checked(on);
            Entry::from(item.on_select(move |app: &mut App, _| refilter(app, data::SCOPE, to)))
        };
        let entries = vec![
            Entry::Label("Spaces".into()),
            item("This space", "space", !all),
            item("All spaces", "all", all),
        ];
        let menu = Menu::new(SCOPES, open.at.clone(), entries).width(160.0).align_end();
        app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
    }
    let label = if all { "All spaces" } else { "This space" };
    pill(app, "pulls/scope", false)
        .label(label)
        .expanded(open.is_some())
        .child(pill_text(app, label, false))
        .child(chevron(app, false))
        .on_press(|app: &mut App| app.open_menu(SCOPES, At::Key("pulls/scope".into(), Side::Bottom)))
}

/// `RepoMenu`: the trigger names the pick without its owner, the rows in full.
#[allow(clippy::too_many_arguments)]
fn repo_menu(
    app: &App,
    id: &'static str,
    heading: &str,
    any: &str,
    names: &[String],
    picked: Option<&str>,
    gitlab: bool,
    pick: fn(&mut App, Value),
) -> El {
    let open = app.menu(id).cloned();
    if let Some(open) = &open {
        let item = |label: &str, to: Value, on: bool| {
            let item = Item::new(label).checked(on);
            Entry::from(item.on_select(move |app: &mut App, _| pick(app, to.clone())))
        };
        let mut entries = vec![
            Entry::Label(heading.into()),
            item(any, Value::Null, picked.is_none()),
            Entry::Separator,
        ];
        let own = names.iter().map(|n| item(n, n.as_str().into(), picked == Some(n)));
        entries.extend(own);
        let menu = Menu::new(id, open.at.clone(), entries).width(256.0);
        app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
    }
    let on = picked.is_some();
    let label = picked.map_or(any, |p| p.split_once('/').map_or(p, |(_, name)| name));
    let mark = if gitlab { &dray::GIT_LAB } else { &dray::GIT_HUB };
    let key = format!("{id}/trigger");
    pill(app, &key, on)
        .label(label)
        .expanded(open.is_some())
        .child(pill_ink(app, icon(mark, 14.0), on))
        .child(pill_text(app, label, on).max_w(160.0).truncate())
        .child(chevron(app, on))
        .on_press(move |app: &mut App| app.open_menu(id, At::Key(key.clone(), Side::Bottom)))
}
