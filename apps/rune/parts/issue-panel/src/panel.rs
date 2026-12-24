//! The issues a session's work is against, one collapsible row each (`IssuePanel.tsx`).
//!
//! The rows are the session's **links**, which carry an identifier and a title,
//! so there is something to show before the tracker answers and where it never
//! does. The read fills in the body, the status and the conversation.

use std::collections::HashMap;

use ui_base::dray_core::issues::{
    IssueComment, IssueDetail, IssuePerson, IssuePriority, IssueRef, IssueStateKind, IssueTracker,
};
use ui_base::faces::person_photo;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Tip, Variant, divider};
use ui_base::rune::{Cursor, El, LoopSpec, Mods, ScrollSpec, Side, TextStyle, Tx, col, el, icon, row, text};
use ui_base::store::time::relative;
use ui_base::theme::{SCROLL_BAR, Theme, motion::TRANSITION};
use ui_base::{Action, App, Page, Shortcut, error_text, fade, hint, json, type_};
use ui_issues::{
    IssueName, IssueUnavailable, Pane, Plugins, Spot, data, label_chip, label_dot, priority_icon, priority_menu,
    short_identifier, state_icon, status_menu,
};
use ui_markdown::Markdown;

use crate::{asset, comment};

/// Which rows are shut, and the panel they are shut in: another session's, or
/// one a card has just opened, starts over.
#[derive(Default)]
pub struct Rows {
    scope: String,
    /// The reader last put up, whose going away stops the reads.
    reader: String,
    shut: HashMap<String, bool>,
    /// Whether they are too tall for the panel: then a bar takes its room from them.
    overflows: bool,
}

/// One panel: a session's, or the Issues page's pick under none.
struct Panel<'a> {
    app: &'a App,
    session: Option<&'a str>,
    links: Vec<IssueRef>,
    /// The one row that is no link, a card's pick, which closes and is not unlinked.
    loose: Option<String>,
    /// Refresh is on the first row in a bot's chat, whose pane has no strip to hold it.
    refresh: bool,
    /// The card press that put this up. Another starts from the top.
    click: u64,
}

/// What a card's pick leads: its own link where there is one, which keeps that
/// row's Unlink, then the rest. Answers the pick's identifier where it is no link.
fn arrange(plugins: &Plugins, links: &[IssueRef], picked: Option<&IssueRef>) -> (Vec<IssueRef>, Option<String>) {
    let Some(picked) = picked else {
        return (links.to_vec(), None);
    };
    // A nested GitLab project's issue may have been saved without its host, so
    // only the address can say the two spellings are one.
    let same = |l: &IssueRef| {
        (!l.url.is_empty() && l.url == picked.url) || plugins.same_issue(&l.identifier, &picked.identifier)
    };
    let linked = links.iter().find(|l| same(l));
    let rest = links.iter().filter(|l| !same(l));
    let rows = std::iter::once(linked.unwrap_or(picked)).chain(rest).cloned();
    (rows.collect(), linked.is_none().then(|| picked.identifier.clone()))
}

fn names(links: &[IssueRef]) -> impl Iterator<Item = &String> {
    links.iter().map(|l| &l.identifier)
}

/// The read behind `links`, once it has begun.
fn pane_of<'a>(app: &'a App, spot: Spot, links: &[IssueRef]) -> Option<&'a Pane> {
    let pane = data(app).pane(spot);
    names(pane.issues()).eq(names(links)).then_some(pane)
}

/// Whether the session's issues are being read, or `None` where it has none.
/// With no session, the issue a page has beside it.
pub fn reading(app: &App, id: &str) -> Option<bool> {
    if id.is_empty() {
        let pane = data(app).pane(Spot::Page);
        return (!pane.issues().is_empty()).then(|| pane.loading());
    }
    let own = app.store.session(id).map_or(&[][..], |i| &i.issues);
    let picked = app.card_issues.get(id).map(|p| &p.issue);
    let links = arrange(data(app).plugins(), own, picked).0;
    (!links.is_empty()).then(|| pane_of(app, Spot::Task, &links).is_some_and(Pane::loading))
}

/// Refresh, in whichever pane is up.
pub fn refresh(app: &mut App) {
    let on_page = app.nav.page == Page::Issues;
    ui_issues::refresh_pane(app, if on_page { Spot::Page } else { Spot::Task });
}

/// A session's Issue tab.
pub fn session(app: &App, id: &str) -> El {
    let item = app.store.session(id);
    let links = item.map_or(&[][..], |i| &i.issues);
    let picked = app.card_issues.get(id);
    let (links, loose) = arrange(data(app).plugins(), links, picked.map(|p| &p.issue));
    let click = picked.map_or(0, |p| p.click);
    let panel = Panel {
        app,
        session: Some(id),
        links,
        loose,
        refresh: item.is_some_and(|i| app.store.bot_at(&i.cwd).is_some()),
        click,
    };
    panel.draw(format!("{id}/{click}"))
}

/// One issue under no session.
pub fn alone(app: &App, issue: &IssueRef) -> El {
    let panel = Panel {
        app,
        session: None,
        links: vec![issue.clone()],
        loose: None,
        refresh: false,
        click: 0,
    };
    panel.draw("page".into())
}

fn note(look: &Theme, said: &str) -> El {
    text(said).font(type_::UI).color(look.c.muted_foreground).wrap()
}

impl Panel<'_> {
    fn draw(&self, scope: String) -> El {
        let look = self.app.look();
        if self.links.is_empty() {
            return col().px(12.0).py(16.0).child(note(look, "No issue on this session."));
        }
        let pane = pane_of(self.app, self.spot(), &self.links);
        // Before its first read, what is held already is what shows.
        let detail = |id: &str| match pane {
            Some(pane) => pane.detail(id),
            None => data(self.app).held_detail(id),
        };
        let loading = pane.is_none_or(Pane::loading);
        // Beside the rows it failed to update: they stay, with what they last held.
        let failed = pane.and_then(Pane::unavailable).map(|e| {
            let unread = self.links.iter().find(|l| detail(&l.identifier).is_none());
            self.failure(unread.unwrap_or(&self.links[0]), e)
        });
        let last = self.links.len() - 1;
        let rows = self.links.iter().enumerate().flat_map(|(i, link)| {
            let detail = detail(&link.identifier).map(|d| &**d);
            let row = self.row(&scope, i, link, detail, loading);
            [Some(row), (i < last).then(|| divider(look))]
        });
        let overflows = self.app.part::<Rows>().is_some_and(|r| r.overflows);
        let rows = col()
            .key(format!("issue-panel/{}", self.click))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pt(2.0)
            .pr(if overflows { SCROLL_BAR } else { 0.0 })
            .scroll(ScrollSpec::default())
            .on_scroll_offset_state(|app: &mut App, at, tx| {
                let held = &mut app.part_mut::<Rows>().overflows;
                let over = at.max[1] > 0.5;
                if *held == over {
                    tx.live_only();
                }
                *held = over;
            })
            .instant_changes()
            .child(self.reader(&scope))
            .children(failed)
            .children(rows.flatten());
        look.scroll_bar().fill_viewport(rows)
    }

    fn spot(&self) -> Spot {
        match self.session {
            Some(_) => Spot::Task,
            None => Spot::Page,
        }
    }

    /// Says what is on screen while it is, so nothing hidden is read. The
    /// issues page says it for its own pick.
    fn reader(&self, scope: &str) -> El {
        let (scope, links) = (scope.to_string(), self.links.clone());
        let key = names(&links).fold(format!("read/{scope}"), |key, id| format!("{key}/{id}"));
        let gone = key.clone();
        let reads = self.session.is_some();
        el().key(key.clone())
            .size(0.0, 0.0)
            .on_mount(move |app: &mut App, _: &mut Tx| {
                let rows = app.part_mut::<Rows>();
                rows.reader.clone_from(&key);
                if rows.scope != scope {
                    rows.scope.clone_from(&scope);
                    rows.shut.clear();
                }
                // The first is open: the oldest link, which the work began on, or a card's pick.
                for (i, link) in links.iter().enumerate() {
                    rows.shut.entry(row_key(link)).or_insert(i > 0);
                }
                if reads {
                    ui_issues::show_task_issues(app, links.clone(), true);
                }
            })
            .on_unmount(move |app: &mut App, _: &mut Tx| {
                // The next one may have come up already.
                if reads && app.part_mut::<Rows>().reader == gone {
                    let shown = data(app).pane(Spot::Task).issues().to_vec();
                    ui_issues::show_task_issues(app, shown, false);
                }
            })
    }

    fn failure(&self, link: &IssueRef, e: &IssueUnavailable) -> El {
        let look = self.app.look();
        let said = match e {
            IssueUnavailable::NotConnected => "Connect a tracker on the Issues page to see this issue.".into(),
            _ => data(self.app)
                .plugins()
                .error_text(e, IssueTracker::of(&link.identifier)),
        };
        let line = text(said).font(type_::UI).color(look.c.destructive).wrap();
        row().w_full().px(12.0).py(8.0).child(line.min_w(0.0).shrink())
    }

    fn row(&self, scope: &str, i: usize, link: &IssueRef, detail: Option<&IssueDetail>, loading: bool) -> El {
        let look = self.app.look();
        let c = &look.c;
        let key = row_key(link);
        // A lone issue is always open: a chevron that can only point down says nothing.
        let folds = self.links.len() > 1;
        let rows = self.app.part::<Rows>().filter(|r| r.scope == scope);
        let shut = rows.and_then(|r| r.shut.get(&key)).copied().unwrap_or(i > 0);
        let open = !folds || !shut;

        let tracker = IssueTracker::of(&link.identifier);
        let plugins = data(self.app).plugins();
        // A slot only where the tracker has priorities, or a glyph on every row
        // would say the work is unranked where nobody was asked.
        let priority = plugins.has_priority(tracker).then(|| match detail {
            Some(d) => priority_menu(self.app, &key, &name_of(link, d), d.issue.priority),
            // Waits for the read: a menu opened on a guess has nothing to write with.
            None => priority_icon(look, IssuePriority::None),
        });
        let status = match detail {
            Some(d) => status_menu(self.app, &key, &name_of(link, d), &d.issue.state, &d.states),
            None => {
                let said = if loading { "Loading" } else { "Unknown" };
                state_icon(look, IssueStateKind::Other, None, Some(said))
            }
        };
        let number = TextStyle {
            features: "'tnum' 1",
            ..type_::medium(type_::UI)
        };
        let title = detail.map_or(&link.title, |d| &d.issue.title);

        let head = row()
            .key("head")
            .w_full()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(10.0)
            .hover_group_pointer()
            .children(folds.then(|| {
                icon(&lucide::CHEVRON_RIGHT, 14.0)
                    .color(c.muted_foreground)
                    .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
                    .rotate_motion(TRANSITION)
            }))
            .children(priority)
            .child(
                text(short_identifier(&link.identifier))
                    .font(number)
                    .color(c.foreground),
            )
            .child(status)
            .child(
                text(title.clone())
                    .font(type_::UI)
                    .color(c.muted_foreground)
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(self.actions(i, link));
        let url = link.url.clone();
        let leave = move |_: &mut App, tx: &mut Tx| browse(&url, tx);
        let head = head.on_press_with(Mods::CMD, leave);
        let head = if folds {
            let shuts = key.clone();
            head.role("button")
                .expanded(open)
                .cursor(Cursor::Pointer)
                .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
                .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
                .press_on_return()
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.part_mut::<Rows>().shut.insert(shuts.clone(), !shut);
                })
        } else {
            head
        };
        col()
            .key(key)
            .w_full()
            .child(head)
            .children(open.then(|| self.body(link, tracker, detail, loading)))
    }

    fn actions(&self, i: usize, link: &IssueRef) -> El {
        let look = self.app.look();
        let button = |name: &str, icon| {
            Button::new(name.to_string())
                .icon(icon)
                .icon_size(14.0)
                .variant(Variant::Ghost)
                .size(Size::IconSm)
                .muted()
        };
        let id = &link.identifier;
        // A card's pick has no id, being no link.
        let unlink = self.session.filter(|_| !link.id.is_empty()).map(|session| {
            let (session, key) = (session.to_string(), link.id.clone());
            button("unlink", &lucide::UNLINK)
                .name(format!("Remove {id}"))
                .build(look)
                .help(format!("Remove {id} from this session"))
                .group_opacity(0.0, 1.0)
                .on_press(move |app: &mut App, _: &mut Tx| unlink(app, session.clone(), &key))
        });
        let url = link.url.clone();
        let browse = button("browse", &lucide::EXTERNAL_LINK)
            .name(format!("Open {id} in the browser"))
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| browse(&url, tx));
        let close = self.session.filter(|_| self.loose.as_ref() == Some(id)).map(|session| {
            let session = session.to_string();
            button("close", &lucide::X)
                .name(format!("Close {id}"))
                .build(look)
                .help("Close")
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.card_issues.remove(&session);
                })
        });
        row()
            .gap(2.0)
            .items_center()
            .children(unlink)
            .child(browse)
            .children((self.refresh && i == 0).then(|| self.refresh_button()))
            .children(close)
    }

    /// `RefreshButton` of `RightPanel.tsx`, whose glyph turns while a read is out.
    fn refresh_button(&self) -> El {
        let look = self.app.look();
        let c = &look.c;
        let loading = pane_of(self.app, self.spot(), &self.links).is_some_and(Pane::loading);
        let mut glyph = icon(&lucide::REFRESH_CW, 12.0)
            .color(fade(c.muted_foreground, 0.6))
            .group_color(c.muted_foreground);
        if loading {
            glyph = glyph.looping(LoopSpec::rotation(1.0));
        }
        let key = "issue-panel/refresh";
        let button = Button::new(key)
            .name("Refresh")
            .leading(glyph)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .build(look)
            .on_press(|app: &mut App, _: &mut Tx| refresh(app));
        let tip = Tip::new("Refresh").keys(hint(self.app, &[Shortcut::PanelRefresh]));
        self.app.tip(key, button, tip.side(Side::Left))
    }

    /// Its people, its description, then what has been said on it.
    fn body(&self, link: &IssueRef, tracker: IssueTracker, detail: Option<&IssueDetail>, loading: bool) -> El {
        let look = self.app.look();
        let Some(detail) = detail else {
            let said = if loading {
                "Reading the issue…"
            } else {
                "Could not read this issue."
            };
            return col().px(12.0).pb(12.0).child(note(look, said));
        };
        let key = &detail.issue.id;
        let labels = &detail.issue.labels;
        let chips = row()
            .flex_wrap()
            .gap(4.0)
            .children(labels.iter().map(|l| label_chip(look, l, type_::UI, look.c.foreground)));
        let description = match detail.description.as_deref().filter(|d| !d.is_empty()) {
            Some(source) => asset::description(self.app, &format!("issue/{key}"), source),
            None => note(look, "No description."),
        };
        let commenting = data(self.app).plugins().can_comment(tracker);
        let said = (!detail.comments.is_empty() || commenting).then(|| {
            let comments = detail.comments.iter().enumerate();
            let boxed = commenting.then(|| comment::draw(self.app, &name_of(link, detail), tracker));
            col()
                .w_full()
                .gap(12.0)
                .child(divider(look))
                .children(comments.map(|(n, c)| self.comment(&format!("issue/{key}/comment/{n}"), c)))
                .children(boxed)
        });
        col()
            .key("body")
            .w_full()
            .gap(12.0)
            .px(12.0)
            .pb(12.0)
            .child(self.facts(detail))
            .children((!labels.is_empty()).then_some(chips))
            .child(description)
            .children(said)
    }

    /// Who filed it leads, since that always has an answer.
    fn facts(&self, detail: &IssueDetail) -> El {
        let look = self.app.look();
        let issue = &detail.issue;
        let line = |said: String| text(said).font(type_::UI).color(look.c.muted_foreground);
        let with = |mark: El, said: String| {
            row()
                .max_w_full()
                .items_center()
                .gap(6.0)
                .child(mark)
                .child(line(said).wrap().min_w(0.0).shrink())
        };
        let who = |p: &IssuePerson, said: String| with(avatar(look, p), said);
        let updated = relative(&issue.updated_at, self.app.now);
        row()
            .flex_wrap()
            .items_center()
            .gaps(6.0, 12.0)
            .children(issue.author.as_ref().map(|p| who(p, format!("{} opened this", p.name))))
            .children(issue.assignee.as_ref().map(|p| who(p, p.name.clone())))
            .children(
                issue
                    .issue_type
                    .as_ref()
                    .map(|t| with(label_dot(look, t), t.name.clone())),
            )
            .children(issue.project.clone().filter(|p| !p.is_empty()).map(line))
            .children((!issue.updated_at.is_empty()).then(|| line(format!("Updated {updated}"))))
    }

    fn comment(&self, key: &str, comment: &IssueComment) -> El {
        let look = self.app.look();
        let c = &look.c;
        let line = |said: String, ink| text(said).font(type_::UI).color(ink);
        let head = row()
            .items_center()
            .gap(6.0)
            .child(avatar(look, &comment.author))
            .child(line(comment.author.name.clone(), c.foreground))
            .child(line(relative(&comment.created_at, self.app.now), c.muted_foreground));
        let body = Markdown::new(key, comment.body.clone()).render(self.app);
        col()
            .key(format!("{key}/row"))
            .w_full()
            .gap(4.0)
            .child(head)
            .child(body)
    }
}

fn avatar(look: &Theme, person: &IssuePerson) -> El {
    person_photo(look, &person.name, 16.0, person.avatar.as_deref())
}

/// What a write names. The identifier is the *link's*, which its body is kept
/// under, and the id the *detail's*, the tracker's own: the two spellings part
/// after a team move.
fn name_of(link: &IssueRef, detail: &IssueDetail) -> IssueName {
    IssueName {
        identifier: link.identifier.clone(),
        ..IssueName::from(&detail.issue)
    }
}

/// A card's pick carries no id, being no link.
fn row_key(link: &IssueRef) -> String {
    let id = if link.id.is_empty() { &link.identifier } else { &link.id };
    format!("issue/{id}")
}

/// The tracker's own page, in the reader's browser and never the task's.
pub fn browse(url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open the issue: {e:?}");
    }
}

/// Takes a link off a session, which keeps the issue.
fn unlink(app: &mut App, session: String, key: &str) {
    let args = json!({ "sessionId": session, "key": key });
    app.call("unlink_issue", args, move |app, reply, tx| {
        let left = reply
            .map_err(|e| error_text(&e))
            .and_then(|v| serde_json::from_value::<Vec<IssueRef>>(v).map_err(|e| e.to_string()));
        match left {
            Ok(left) => {
                let store = &mut app.store;
                let held = store.sessions.iter_mut().chain(store.settled.iter_mut().flatten());
                held.filter(|i| i.session_id == session)
                    .for_each(|i| i.issues.clone_from(&left));
            }
            Err(e) => app.act(Action::Notice(e), tx),
        }
    });
}

/// Shows an issue in the chat's Issue tab, in front of its links and open.
///
/// A bot's chat draws its sessions from before an agent switch as one, so a
/// card there can name an older one: the pane is the current one's.
pub fn show(app: &mut App, session: &str, issue: &IssueRef, tx: &mut Tx) {
    let bot = app.store.session(session).and_then(|i| app.store.bot_at(&i.cwd));
    let chat = bot.and_then(|b| app.store.bot_session(b)).map(|i| i.session_id.clone());
    let owner = chat.unwrap_or_else(|| session.to_string());
    let click = app.card_issues.get(&owner).map_or(1, |p| p.click + 1);
    let pick = ui_base::CardIssue {
        issue: issue.clone(),
        click,
    };
    app.card_issues.insert(owner, pick);
    app.act(Action::Panel(Some(ui_base::PanelTab::Issue)), tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str, identifier: &str, url: &str) -> IssueRef {
        serde_json::from_value(
            json!({ "tracker": "linear", "id": id, "identifier": identifier, "title": "", "url": url }),
        )
        .unwrap()
    }

    #[test]
    fn a_tab_is_there_for_a_link_or_a_cards_pick() {
        let mut app = App::bare();
        assert_eq!(reading(&app, "s"), None);
        let issue = link("1", "DRA-1", "u1");
        app.card_issues
            .insert("s".into(), ui_base::CardIssue { issue, click: 1 });
        assert_eq!(reading(&app, "s"), Some(false));
        assert_eq!(reading(&app, ""), None);
    }

    #[test]
    fn a_cards_pick_leads_and_its_link_stands_in() {
        let links = [link("1", "DRA-1", "u1"), link("2", "DRA-2", "u2")];
        let named = |(rows, loose): (Vec<IssueRef>, Option<String>)| {
            let rows: Vec<_> = rows.into_iter().map(|r| format!("{}{}", r.identifier, r.id)).collect();
            (rows.join(" "), loose)
        };
        assert_eq!(
            named(arrange(&Plugins::default(), &links, None)),
            ("DRA-11 DRA-22".into(), None)
        );
        let picked = link("", "dra-2", "");
        assert_eq!(
            named(arrange(&Plugins::default(), &links, Some(&picked))),
            ("DRA-22 DRA-11".into(), None)
        );
        let loose = link("", "acme/web#3", "u3");
        assert_eq!(
            named(arrange(&Plugins::default(), &links, Some(&loose))),
            ("acme/web#3 DRA-11 DRA-22".into(), Some("acme/web#3".into()))
        );
        // The same address is the same issue, however it was spelled.
        let moved = link("", "ENG-9", "u1");
        assert_eq!(named(arrange(&Plugins::default(), &links, Some(&moved))).1, None);
    }
}
