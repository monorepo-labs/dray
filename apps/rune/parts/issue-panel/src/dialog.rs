//! Files an issue on any tracker that takes one (`NewIssueDialog.tsx`).

use ui_base::dray_core::issues::{Issue, IssueLabel, IssuePriority, IssueTracker};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Dialog, Item, Layer, Menu, Size, Variant, menu_trigger, spinner};
use ui_base::rune::{El, Icon, Key, KeyEvent, Side, TextEdit, TextStyle, Tx, col, icon, row, text, text_input};
use ui_base::theme::Theme;
use ui_base::{Action, App, json, type_};
use ui_issues::{
    IssueFilters, IssueGroup, IssueUnavailable, PRIORITIES, Plugins, as_unavailable, label_dot, priority_icon,
    priority_label,
};

use crate::new_issue::{Draft, place_for, places_of, remember_place, to_new_issue, tracker_page, unanswered};
use crate::panel::browse;

/// The places on a tracker, and the labels and types of the one it was asked about.
struct Held {
    tracker: IssueTracker,
    place: Option<String>,
    filters: IssueFilters,
}

pub struct Form {
    /// Where the page is, which a new draft starts on.
    from: (IssueTracker, Option<String>),
    pub draft: Draft,
    title: TextEdit,
    body: TextEdit,
    pub busy: bool,
    pub failed: Option<String>,
    unread: Option<String>,
    held: Option<Held>,
    asked: Option<(IssueTracker, Option<String>)>,
    /// Names this form, so an answer for one since dropped finds nobody.
    serial: u64,
    /// The newest read of places. An older one's answer is not this one's.
    turn: u64,
}

#[derive(Default)]
pub struct Forms {
    pub open: Option<Form>,
    /// What is being written, until it is cancelled or filed. The page can drop
    /// the form without closing it, when its tracker answers signed out.
    kept: Option<Draft>,
    serial: u64,
}

fn written(draft: &Draft) -> Option<Draft> {
    draft.written().then(|| draft.clone())
}

impl Forms {
    fn open(
        &mut self,
        trackers: &[IssueTracker],
        from: (IssueTracker, Option<String>),
        blank: impl Fn(IssueTracker, Option<String>) -> Draft,
    ) {
        let Some(first) = trackers.first() else { return };
        let kept = self.kept.clone().filter(|d| trackers.contains(&d.tracker));
        let draft = kept.unwrap_or_else(|| match trackers.contains(&from.0) {
            true => blank(from.0, from.1.clone()),
            false => blank(*first, None),
        });
        self.serial += 1;
        self.open = Some(Form {
            from,
            title: TextEdit::new(&draft.title),
            body: TextEdit::new(&draft.body),
            draft,
            busy: false,
            failed: None,
            unread: None,
            held: None,
            asked: None,
            serial: self.serial,
            turn: 0,
        });
    }

    /// Changes the draft, as a pick or a keystroke does.
    pub fn set(&mut self, change: impl FnOnce(&mut Draft)) {
        let Some(form) = &mut self.open else { return };
        change(&mut form.draft);
        form.failed = None;
        self.kept = written(&form.draft);
    }

    /// Escape and a press outside keep what was written; Cancel does not.
    fn close(&mut self, cancel: bool) {
        let Some(form) = self.open.take_if(|f| !f.busy) else {
            return;
        };
        // A blank form leaves alone what a failed create put back behind it.
        if form.draft.written() {
            self.kept = if cancel { None } else { Some(form.draft) };
        }
    }

    /// Takes the draft to file it. `None` where it is not ready, or already on its way.
    fn submit(&mut self) -> Option<(u64, Draft, Option<String>)> {
        let form = self.open.as_mut().filter(|f| !f.busy && f.ready())?;
        form.busy = true;
        form.failed = None;
        // Not offered again while it is on its way, or it could be filed twice.
        self.kept = None;
        Some((form.serial, form.draft.clone(), form.at()))
    }

    fn fail(&mut self, serial: u64, draft: Draft, why: String) {
        self.kept.get_or_insert(draft);
        if let Some(form) = self.open.as_mut().filter(|f| f.serial == serial) {
            form.failed = Some(why);
            form.busy = false;
        }
    }
}

impl Form {
    fn filters(&self) -> Option<&IssueFilters> {
        let held = self.held.as_ref().filter(|h| h.tracker == self.draft.tracker)?;
        Some(&held.filters)
    }

    /// The labels and types on offer, once they are this place's own. Another's
    /// stay off until its read lands.
    fn own(&self) -> Option<&IssueFilters> {
        let held = self.held.as_ref()?;
        self.filters().filter(|_| held.place == self.repo())
    }

    /// The place its filters are asked for. A Linear team brings none of its own.
    fn repo(&self) -> Option<String> {
        self.draft
            .place
            .clone()
            .filter(|_| self.draft.tracker != IssueTracker::Linear)
    }

    fn places(&self) -> (&'static str, &[IssueGroup]) {
        places_of(self.draft.tracker, self.filters())
    }

    fn at(&self) -> Option<String> {
        place_for(&self.draft, self.places().1)
    }

    fn ready(&self) -> bool {
        let placed = self.at().is_some() || self.places().1.is_empty();
        !self.draft.title.trim().is_empty() && self.filters().is_some() && placed
    }
}

fn forms(app: &mut App) -> &mut Forms {
    app.part_mut()
}

/// The trackers on the Issues page that an issue can be filed on.
fn filing(app: &App) -> Vec<IssueTracker> {
    let data = ui_issues::data(app);
    let rows = data.trackers().on_issues().into_iter();
    rows.filter(|r| r.account.is_some() && data.plugins().can_create(r.id))
        .map(|r| r.id)
        .collect()
}

/// A tracker's logo. A plugin's is its first letter until `icons` has
/// `TrackerIcon`, as React draws one that ships no picture.
fn tracker_mark(look: &Theme, plugins: &Plugins, tracker: IssueTracker) -> El {
    const SIZE: f32 = 14.0;
    let logo = match tracker {
        IssueTracker::Linear => &dray::LINEAR,
        IssueTracker::Github => &dray::GIT_HUB,
        IssueTracker::Gitlab => &dray::GIT_LAB,
        IssueTracker::Plugin(_) => {
            let initial: String = plugins.name(tracker).chars().take(1).collect();
            let letter = text(initial.to_uppercase()).font(type_::medium(type_::XS));
            return row().size(SIZE, SIZE).center().child(letter.color(look.c.foreground));
        }
    };
    icon(logo, SIZE).color(look.c.foreground)
}

/// Puts the form up, on what was being written or on a blank one.
pub fn open(app: &mut App, tracker: IssueTracker, place: Option<String>) {
    // Asked again with the form up, it stays as it is: another would take its
    // place, and what it says went wrong or is filing with it.
    if forms(app).open.is_some() {
        return;
    }
    let trackers = filing(app);
    let prefs = std::mem::take(&mut app.prefs);
    forms(app).open(&trackers, (tracker, place), |t, p| Draft::blank(&prefs, t, p));
    app.prefs = prefs;
    read_filters(app);
}

/// Takes the form down as the page leaving does: nothing is cancelled.
pub fn drop_form(app: &mut App) {
    forms(app).open = None;
}

/// Asks for the places, and for the picked one's labels, where either has moved.
fn read_filters(app: &mut App) {
    let Some(form) = &mut forms(app).open else { return };
    let ask = (form.draft.tracker, form.repo());
    if form.asked.as_ref() == Some(&ask) {
        return;
    }
    form.asked = Some(ask.clone());
    form.unread = None;
    form.turn += 1;
    let of = (form.serial, form.turn);
    ask_filters(app, of, ask.0, ask.1);
}

fn ask_filters(app: &mut App, of: (u64, u64), tracker: IssueTracker, repo: Option<String>) {
    let args = json!({ "tracker": tracker, "repo": repo });
    app.call("list_issue_filters", args, move |app, reply, _| {
        let read = reply.map_err(|e| as_unavailable(&e)).and_then(|v| {
            serde_json::from_value::<IssueFilters>(v).map_err(|e| IssueUnavailable::Other(e.to_string()))
        });
        let why = read
            .as_ref()
            .err()
            .map(|e| ui_issues::data(app).plugins().error_text(e, tracker));
        let Some(form) = forms(app).open.as_mut().filter(|f| (f.serial, f.turn) == of) else {
            return;
        };
        match read {
            Ok(filters) => {
                form.held = Some(Held {
                    tracker,
                    place: repo,
                    filters,
                });
                // The one place there is becomes the pick, so its labels are read.
                if let Some(at) = form.at() {
                    form.draft.place = Some(at);
                }
                read_filters(app);
            }
            // A place that can't be read, the last one used since deleted say,
            // still leaves the others to pick from.
            Err(_) if repo.is_some() => ask_filters(app, of, tracker, None),
            Err(_) => form.unread = why,
        }
    });
}

fn set(app: &mut App, change: impl FnOnce(&mut Draft)) {
    forms(app).set(change);
    read_filters(app);
}

fn submit(app: &mut App) {
    let Some((serial, draft, at)) = forms(app).submit() else {
        return;
    };
    let (tracker, issue) = (draft.tracker, to_new_issue(&draft, at.as_deref()));
    let done = move |app: &mut App, made: Result<Option<Issue>, IssueUnavailable>, tx: &mut Tx| match made {
        Ok(issue) => {
            if let Some(at) = &at {
                remember_place(app, draft.tracker, at);
            }
            forms(app).open = None;
            if let Some(issue) = issue {
                app.act(Action::IssueFiled(Box::new(issue)), tx);
            }
        }
        Err(e) => {
            let plugins = ui_issues::data(app).plugins();
            let why = unanswered(plugins, &e, draft.tracker, "created");
            let why = why.unwrap_or_else(|| plugins.error_text(&e, draft.tracker));
            forms(app).fail(serial, draft, why);
        }
    };
    ui_issues::create_issue(app, tracker, &issue, done);
}

/// A pill of the form: what is picked, and a menu of what could be.
struct Pick<'a> {
    app: &'a App,
    name: &'static str,
    mark: Option<El>,
    icon: Option<&'static Icon>,
    label: String,
    unset: bool,
    disabled: bool,
    /// Stays up, for a menu that takes more than one.
    many: bool,
}

impl Pick<'_> {
    /// The button, and its menu where it is open. The menu goes up after the
    /// dialog, or it would open behind it.
    fn draw(self, menus: &mut Vec<Menu<App>>, options: impl FnOnce() -> Vec<Item<App>>) -> El {
        let look = self.app.look();
        let c = &look.c;
        let id = format!("new-issue/{}", self.name);
        let open = self.app.menu(&id);
        if let Some(open) = open {
            let rows = options().into_iter().map(|row| match self.many {
                true => row.keep_open().into(),
                false => row.into(),
            });
            let menu = Menu::new(format!("{id}/menu"), open.at.clone(), rows.collect());
            menus.push(menu.auto_width().min_width(240.0).max_width(384.0).max_height(320.0));
        }
        let ink = if self.unset && open.is_none() {
            c.muted_foreground
        } else {
            c.foreground
        };
        let mut button = Button::new(id.clone())
            .name(format!("{}: {}", self.name, self.label))
            .label(self.label)
            .label_max(320.0)
            .font(TextStyle { size: 12.8, ..BODY })
            .variant(Variant::Outline)
            .size(Size::Sm)
            .disabled(self.disabled)
            .menu_open(open.is_some())
            .trailing(
                icon(&lucide::CHEVRON_DOWN, 12.0)
                    .color(ink)
                    .group_color(c.foreground)
                    .opacity(0.6),
            );
        if self.unset {
            button = button.muted();
        }
        if let Some(icon) = self.icon {
            button = button.icon(icon);
        }
        if let Some(mark) = self.mark {
            button = button.leading(mark);
        }
        menu_trigger(button.build(look), move |app: &mut App, _: &mut Tx| {
            app.open_menu(id.clone(), At::Key(id.clone(), Side::Bottom))
        })
    }
}

fn option(name: &str, on: bool, pick: impl Fn(&mut App) + 'static) -> Item<App> {
    Item::new(name)
        .checkbox(on)
        .truncate()
        .on_select(move |app: &mut App, _: &mut Tx| pick(app))
}

const TITLE: TextStyle = TextStyle {
    line_height: 24.0,
    ..TextStyle::new(16.0, 500.0)
};
const BODY: TextStyle = TextStyle {
    line_height: 20.0,
    ..type_::UI
};

/// The form over the window, while it is open.
pub fn draw(app: &App) {
    let Some(form) = app.part::<Forms>().and_then(|f| f.open.as_ref()) else {
        return;
    };
    let look = app.look();
    let plugins = ui_issues::data(app).plugins();
    let mut menus = Vec::new();
    let body = col()
        .w_full()
        .gap(16.0)
        .on_key_preview(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let send = matches!(key.key, Key::Enter) && (key.mods.cmd || key.mods.ctrl);
            if send {
                submit(app);
            }
            send
        })
        .child(where_to(app, form, plugins, &mut menus))
        .child(words(look, form))
        .children(pills(app, form, plugins, &mut menus))
        .children(problem(app, form, plugins))
        .child(buttons(look, form));

    let mut dialog = Dialog::new("new-issue", "New issue").heading(body).width(576.0);
    if form.busy {
        dialog = dialog.held();
    }
    app.float(|layer: &mut Layer| {
        dialog.build(look, layer, |app: &mut App, _: &mut Tx| forms(app).close(false));
        for menu in menus {
            menu.build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None);
        }
    });
}

/// Which tracker, and which of its places.
fn where_to(app: &App, form: &Form, plugins: &Plugins, menus: &mut Vec<Menu<App>>) -> El {
    let look = app.look();
    let now = form.draft.tracker;
    let tracker = Pick {
        app,
        name: "Tracker",
        mark: Some(tracker_mark(look, plugins, now)),
        icon: None,
        label: plugins.name(now).into(),
        unset: false,
        disabled: form.busy,
        many: false,
    };
    let tracker = tracker.draw(menus, || {
        let rows = filing(app).into_iter().map(|id| {
            let row = option(plugins.name(id), id == now, move |app| move_to(app, id));
            row.lead(tracker_mark(look, plugins, id))
        });
        rows.collect()
    });
    let (noun, places) = form.places();
    let at = form.at();
    let shown = (!places.is_empty() || form.filters().is_none()) && form.unread.is_none();
    let place = shown.then(|| {
        let named = places.iter().find(|p| Some(&p.id) == at.as_ref());
        let place = Pick {
            app,
            name: noun,
            mark: None,
            icon: None,
            label: named.map_or_else(|| format!("Pick a {noun}"), |p| p.name.clone()),
            unset: named.is_none(),
            disabled: form.busy || places.is_empty(),
            many: false,
        };
        place.draw(menus, || {
            let rows = places.iter().map(|p| {
                let on = Some(&p.id) == at.as_ref();
                let id = p.id.clone();
                option(&p.name, on, move |app| {
                    if !on {
                        let id = id.clone();
                        set(app, |d| (d.place, d.kind, d.labels) = (Some(id), None, Vec::new()));
                    }
                })
            });
            rows.collect()
        })
    });
    // Clear of the cross.
    row().items_center().gap(6.0).pr(32.0).child(tracker).children(place)
}

/// Another tracker keeps the words alone.
fn move_to(app: &mut App, tracker: IssueTracker) {
    let Some(form) = &forms(app).open else { return };
    if form.draft.tracker == tracker {
        return;
    }
    let place = form.from.1.clone().filter(|_| form.from.0 == tracker);
    let blank = Draft::blank(&app.prefs, tracker, place);
    set(app, |d| {
        *d = Draft {
            title: std::mem::take(&mut d.title),
            body: std::mem::take(&mut d.body),
            ..blank
        }
    });
}

fn words(look: &Theme, form: &Form) -> El {
    let c = &look.c;
    let title = text_input(&form.title, TITLE)
        .key("new-issue/title")
        .single_line()
        .label("Title")
        .placeholder("Title", c.muted_foreground)
        .autofocus()
        .on_edit_opt(|app: &mut App| forms(app).open.as_mut().map(|f| &mut f.title))
        .on_input_change(|app: &mut App, _: &mut Tx| typed(app))
        .on_submit(|app: &mut App, _: &mut Tx| submit(app));
    let body = text_input(&form.body, BODY)
        .key("new-issue/body")
        .label("Description")
        .placeholder("Description", c.muted_foreground)
        .min_h(128.0)
        .max_h(320.0)
        .return_inserts_newline(true)
        .on_edit_opt(|app: &mut App| forms(app).open.as_mut().map(|f| &mut f.body))
        .on_input_change(|app: &mut App, _: &mut Tx| typed(app))
        .on_submit(|app: &mut App, _: &mut Tx| submit(app));
    let field = |field: El| {
        let field = field.color(c.foreground).w_full().no_focus_ring();
        if form.busy {
            field.disabled(true).dim(0.5)
        } else {
            field
        }
    };
    col().w_full().gap(8.0).child(field(title)).child(field(body))
}

fn typed(app: &mut App) {
    let forms = forms(app);
    let Some(form) = &forms.open else { return };
    let (title, body) = (form.title.text.clone(), form.body.text.clone());
    forms.set(|d| (d.title, d.body) = (title, body));
}

/// What else it can say, where the tracker and the place have it.
fn pills(app: &App, form: &Form, plugins: &Plugins, menus: &mut Vec<Menu<App>>) -> Option<El> {
    let look = app.look();
    let draft = &form.draft;
    let pill = |name, label: Option<String>| Pick {
        app,
        name,
        mark: None,
        icon: None,
        unset: label.is_none(),
        label: label.unwrap_or_else(|| name.into()),
        disabled: form.busy,
        many: false,
    };
    let offered = |own: fn(&IssueFilters) -> &Vec<IssueLabel>| form.own().map(own).filter(|l| !l.is_empty());

    let kind = offered(|f| &f.issue_types).map(|types| {
        let mut pill = pill("Type", draft.kind.clone());
        match &draft.kind {
            Some(on) => {
                let none = IssueLabel {
                    name: String::new(),
                    color: String::new(),
                };
                pill.mark = Some(label_dot(look, types.iter().find(|t| t.name == *on).unwrap_or(&none)));
            }
            None => pill.icon = Some(&lucide::SHAPES),
        }
        pill.draw(menus, || {
            let rows = types.iter().map(|t| {
                let on = draft.kind.as_ref() == Some(&t.name);
                let name = t.name.clone();
                // Picked again, it clears.
                let row = option(&t.name, on, move |app| {
                    let kind = (!on).then(|| name.clone());
                    set(app, |d| d.kind = kind);
                });
                row.lead(label_dot(look, t))
            });
            rows.collect()
        })
    });

    let priority = plugins.has_priority(draft.tracker).then(|| {
        let now = draft.priority;
        let named = (now != IssuePriority::None).then(|| priority_label(now).to_string());
        let mut pill = pill("Priority", named);
        pill.mark = Some(priority_icon(look, now));
        pill.draw(menus, || {
            let rows = PRIORITIES.into_iter().map(|to| {
                let row = option(priority_label(to), to == now, move |app| {
                    set(app, |d| d.priority = to);
                });
                row.lead(match to {
                    // Its colour is what it says, so it keeps it on a lit row.
                    IssuePriority::Urgent => priority_icon(look, to),
                    _ => priority_icon(look, to).group_color(look.var("--accent-foreground")),
                })
            });
            rows.collect()
        })
    });

    let labels = offered(|f| &f.labels).map(|labels| {
        let picked = &draft.labels;
        let mut pill = pill("Labels", (!picked.is_empty()).then(|| picked.join(", ")));
        pill.icon = Some(&lucide::TAG);
        pill.many = true;
        pill.draw(menus, || {
            let rows = labels.iter().map(|l| {
                let on = picked.contains(&l.name);
                let name = l.name.clone();
                let row = option(&l.name, on, move |app| {
                    let name = name.clone();
                    set(app, |d| match on {
                        true => d.labels.retain(|l| *l != name),
                        false => d.labels.push(name),
                    });
                });
                row.lead(label_dot(look, l))
            });
            rows.collect()
        })
    });

    let pills: Vec<_> = [kind, priority, labels].into_iter().flatten().collect();
    (!pills.is_empty()).then(|| row().flex_wrap().items_center().gap(6.0).children(pills))
}

/// Why it was not filed, and the way to file it by hand.
fn problem(app: &App, form: &Form, plugins: &Plugins) -> Option<El> {
    let look = app.look();
    let said = form.failed.as_ref().or(form.unread.as_ref())?;
    let tracker = form.draft.tracker;
    let held = ui_issues::data(app).held_url(tracker);
    let site = tracker_page(tracker, form.at().as_deref(), held).map(|url| {
        Button::new("new-issue/site")
            .label(format!("Open {}", plugins.name(tracker)))
            .variant(Variant::Outline)
            .size(Size::Sm)
            .trailing(icon(&lucide::EXTERNAL_LINK, 14.0).color(look.c.foreground))
            .build(look)
            .on_press(move |_: &mut App, tx: &mut Tx| browse(&url, tx))
    });
    let said = text(said.clone())
        .font(type_::UI)
        .color(look.c.destructive)
        .wrap_anywhere()
        .grow(1.0)
        .min_w(0.0);
    Some(row().items_start().gap(12.0).child(said).children(site))
}

fn buttons(look: &Theme, form: &Form) -> El {
    let cancel = Button::new("new-issue/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .disabled(form.busy)
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| forms(app).close(true));
    let mut create = Button::new("new-issue/create")
        .label(if form.busy { "Creating…" } else { "Create issue" })
        .disabled(form.busy || !form.ready());
    if form.busy {
        create = create.leading(spinner(16.0, look.c.button_primary_foreground));
    }
    let create = create.build(look).on_press(|app: &mut App, _: &mut Tx| submit(app));
    row().justify_end().gap(8.0).child(cancel).child(create)
}

/// Writes in the open form, as typing does. For snapshots.
pub fn write(app: &mut App, title: &str, body: &str) {
    if let Some(form) = &mut forms(app).open {
        form.title = TextEdit::new(title);
        form.body = TextEdit::new(body);
    }
    typed(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(forms: &mut Forms) {
        let blank = |tracker, place| Draft::blank(&ui_base::Prefs::default(), tracker, place);
        forms.open(&[IssueTracker::Linear], (IssueTracker::Linear, Some("t".into())), blank);
        let form = forms.open.as_mut().unwrap();
        form.held = Some(Held {
            tracker: IssueTracker::Linear,
            place: None,
            filters: IssueFilters {
                teams: vec![IssueGroup {
                    id: "t".into(),
                    name: "Team".into(),
                }],
                ..IssueFilters::default()
            },
        });
    }

    /// Presses Create on a written form, with the server answering `reply`.
    fn file(reply: ui_base::Reply) -> App {
        let mut app = App::with_parts(&[&crate::IssuePanel]);
        app.replies(&[("create_issue", reply)]);
        open(forms(&mut app));
        forms(&mut app).set(|d| d.title = "Fix it".into());
        submit(&mut app);
        app
    }

    #[test]
    fn an_issue_filed_with_an_answer_nobody_can_read_is_not_offered_again() {
        let mut app = file(Ok(json!({ "of": "another version" })));
        assert!(forms(&mut app).open.is_none());
        assert!(forms(&mut app).kept.is_none());
    }

    #[test]
    fn a_refused_issue_keeps_its_words() {
        let mut app = file(Err("No.".into()));
        let form = forms(&mut app).open.as_ref().unwrap();
        assert_eq!((form.busy, form.failed.as_deref()), (false, Some("No.")));
        assert_eq!(form.draft.title, "Fix it");
    }

    #[test]
    fn asking_for_a_form_with_one_up_leaves_it_as_it_is() {
        let again = |app: &mut App| {
            let ask = Action::NewIssue(Some((IssueTracker::Linear, Some("other".into()))));
            app.act(ask, &mut Tx::default());
        };
        let mut app = file(Err("No.".into()));
        again(&mut app);
        let form = forms(&mut app).open.as_ref().unwrap();
        assert_eq!(
            (form.failed.as_deref(), form.draft.title.as_str()),
            (Some("No."), "Fix it")
        );

        let mut app = file(ui_base::snapshot::WAITING);
        let serial = forms(&mut app).open.as_ref().unwrap().serial;
        again(&mut app);
        let form = forms(&mut app).open.as_ref().unwrap();
        assert_eq!((form.busy, form.serial), (true, serial));
    }

    fn title(forms: &Forms) -> &str {
        let form = forms.open.as_ref().unwrap();
        assert_eq!(form.title.text, form.draft.title);
        &form.draft.title
    }

    fn write(forms: &mut Forms, title: &str) {
        forms.open.as_mut().unwrap().title = TextEdit::new(title);
        forms.set(|d| d.title = title.into());
    }

    /// The page drops the form without closing it when its list answers signed out.
    #[test]
    fn what_was_typed_survives_the_page_dropping_the_form() {
        let mut forms = Forms::default();
        open(&mut forms);
        write(&mut forms, "Broken login");
        forms.open = None;

        open(&mut forms);
        assert_eq!(title(&forms), "Broken login");
        forms.close(true);

        open(&mut forms);
        assert_eq!(title(&forms), "");
    }

    #[test]
    fn an_issue_being_filed_is_not_offered_again_and_comes_back_if_it_fails() {
        let mut forms = Forms::default();
        open(&mut forms);
        write(&mut forms, "Broken login");
        let (serial, draft, at) = forms.submit().unwrap();
        assert_eq!(at.as_deref(), Some("t"));
        assert!(forms.submit().is_none(), "filed once");
        forms.open = None;

        open(&mut forms);
        assert_eq!(title(&forms), "");
        forms.fail(serial, draft, "No.".into());
        assert_eq!(forms.open.as_ref().unwrap().failed, None, "another form's failure");
        // Cancelling the blank form is not cancelling the one that failed.
        forms.close(true);

        open(&mut forms);
        assert_eq!(title(&forms), "Broken login");
    }

    #[test]
    fn a_form_being_filed_does_not_close() {
        let mut forms = Forms::default();
        open(&mut forms);
        write(&mut forms, "Broken login");
        let (serial, draft, _) = forms.submit().unwrap();
        forms.close(true);
        assert!(forms.open.as_ref().is_some_and(|f| f.busy));
        forms.fail(serial, draft, "No.".into());
        let form = forms.open.as_ref().unwrap();
        assert_eq!((form.busy, form.failed.as_deref()), (false, Some("No.")));
    }
}
