//! A task's pull request, posted by `dray session merge-card`. Whole while it
//! is new and unmerged; one line once merged, or once the reader has moved on.
//! It never goes away unmerged.

use rune::{Color, Cursor, El, TextDecoration, TextStyle, Tx, col, row, text};
use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::events::BackgroundTask;
use ui_base::faces::{self, Avatar, Mood};
use ui_base::icons::{self, checks_running};
use ui_base::store::one_line;
use ui_base::theme::{Palette, Theme};
use ui_base::{Action, App, fade, kit, radius, type_};
use ui_prs::{MergeVerdict, PrChecksState, PrMark, PrMarkState, merge_verdict};

use crate::card::{Card, facts, running_label};
use crate::{Shown, State, auto_merge_hint, merge_control, state};

/// `max-w-lg`.
pub const WIDTH: f32 = 512.0;
/// How long the browser waits before a `title`.
const TITLE_DELAY: f64 = 0.5;
/// How many of the reader's messages an unmerged card stays whole for. On the
/// very next one it hid a pull request they had not got to yet.
const FULL_FOR: usize = 3;

pub fn conflicted(pr: &PrMark) -> bool {
    pr.state == PrMarkState::Open && merge_verdict(pr) == MergeVerdict::Conflict
}

/// What GitHub says about merging, in its tone. Empty where a glyph or a button
/// says it already.
fn status(look: &Theme, pr: Option<&PrMark>) -> (&'static str, Color) {
    let c = &look.c;
    let Some(pr) = pr else {
        return ("Reading status…", c.muted_foreground);
    };
    match merge_verdict(pr) {
        MergeVerdict::Merged => ("Merged", c.muted_foreground),
        MergeVerdict::Closed => ("Closed without merging", c.muted_foreground),
        MergeVerdict::Unknown => ("Checking mergeability…", c.accent_command),
        MergeVerdict::Behind => ("Behind base", c.accent_command),
        MergeVerdict::Blocked => ("Blocked", c.accent_command),
        MergeVerdict::Conflict | MergeVerdict::Draft | MergeVerdict::Unstable | MergeVerdict::Ready => {
            ("", c.muted_foreground)
        }
    }
}

/// The surface both cards sit on: a shadow lifts it in light, a hairline draws
/// it in dark, where there is no shadow to cast.
pub fn surface(look: &Theme, e: El) -> El {
    let raised = look.shadow("--shadow-raised-card");
    let shadow = if raised.is_empty() {
        look.shadow("--shadow-card")
    } else {
        raised
    };
    let e = e
        .w_full()
        .max_w(WIDTH)
        .self_start()
        .radius(radius::XL)
        .fill(look.c.card);
    kit::shadows(e, shadow)
}

pub fn draw(app: &App, session: &str, card: Card) -> El {
    let look = app.look();
    let pr = ui_prs::pr_numbered(app, &card.repo, card.number).flatten();
    let merged = pr.is_some_and(|pr| pr.state == PrMarkState::Merged);
    let bot = bot_of(app, session);
    let open = pr.filter(|pr| pr.state == PrMarkState::Open);
    let compact = compact(app, session, &card);
    let title = one_line(app.store.session(&card.task).map_or(&card.title, |i| &i.title));
    let tasks: &[BackgroundTask] = match merged {
        true => &[],
        false => app.store.tasks.get(&card.task).map_or(&[], Vec::as_slice),
    };

    let ready = open.is_some_and(|pr| merge_verdict(pr) == MergeVerdict::Ready);
    let via = ready.then(|| merge_control::via(app, &card)).flatten();
    let blocked = via.and_then(|via| ui_prs::merge_block(app, &via));
    let control = open.and_then(|pr| match merge_verdict(pr) {
        MergeVerdict::Ready if blocked.is_some() => None,
        MergeVerdict::Ready => Some(merge_control::merge(app, &card, pr, !compact, bot.is_some())),
        MergeVerdict::Conflict => Some(merge_control::fix_conflicts(app, &card, compact)),
        _ => None,
    });
    let line = Line {
        app,
        card: &card,
        bot: bot.is_some(),
        title,
    };
    let drawn = match compact {
        true => line.compact(pr, merged, tasks, control),
        false => surface(look, line.whole(pr, blocked, tasks, control)),
    };
    let hint = offered(app, session, &card).and_then(|bot| auto_merge_hint::draw(app, &card.id, bot));

    let id = card.id.clone();
    let mounted = Shown {
        session: session.into(),
        card: card.clone(),
    };
    col()
        .key(format!("merge-card/{}", card.id))
        .w_full()
        .items_start()
        .gap(8.0)
        .child(drawn.key(format!("merge-card/{}/{compact}", card.id)))
        .children(hint)
        .on_mount(move |app: &mut App, _: &mut Tx| mount(app, mounted.clone()))
        .on_unmount(move |app: &mut App, _: &mut Tx| unmount(app, &id))
}

fn bot_of<'a>(app: &'a App, session: &str) -> Option<&'a Bot> {
    app.store.session(session).and_then(|i| app.store.bot_at(&i.cwd))
}

/// Whether the card is down to one line. One no longer among the open or
/// recently merged has nothing left to land, whichever way it went.
fn compact(app: &App, session: &str, card: &Card) -> bool {
    let landed = |pr: Option<&PrMark>| pr.is_none_or(|pr| pr.state == PrMarkState::Merged);
    ui_prs::pr_numbered(app, &card.repo, card.number).is_some_and(landed)
        || facts(app, session).after.get(&card.id).is_some_and(|n| *n >= FULL_FOR)
}

/// The bot whose Auto merge the strip under a card may offer.
pub fn offered<'a>(app: &'a App, session: &str, card: &Card) -> Option<&'a Bot> {
    let pr = ui_prs::pr_numbered(app, &card.repo, card.number).flatten()?;
    let open = pr.state == PrMarkState::Open && !compact(app, session, card);
    bot_of(app, session).filter(|_| open)
}

fn mount(app: &mut App, shown: Shown) {
    // Said by the chat's own server, where no list has told us yet.
    if shown.card.beside {
        let server = app.wire().server_of_session(&shown.session);
        app.note_session(&shown.card.task, &server);
    }
    let here = app.nav.visit;
    let state = app.part_mut::<State>();
    state.shown.insert(shown.card.id.clone(), shown);
    state.fixes.retain(|((visit, _), _), _| *visit == here);
    state.hints.retain(|(visit, _), _| *visit == here);
    crate::watch(app);
    crate::cards_read(app);
}

fn unmount(app: &mut App, id: &str) {
    app.part_mut::<State>().shown.remove(id);
    crate::watch(app);
}

/// The parts a whole card and a one-line one share.
struct Line<'a> {
    app: &'a App,
    card: &'a Card,
    /// In a bot's chat, where a task opens beside it.
    bot: bool,
    title: String,
}

impl Line<'_> {
    fn key(&self, part: &str) -> String {
        format!("card/{}/{part}", self.card.id)
    }

    fn whole(&self, pr: Option<&PrMark>, blocked: Option<String>, tasks: &[BackgroundTask], control: Option<El>) -> El {
        let look = self.app.look();
        let c = &look.c;
        let open = pr.filter(|pr| pr.state == PrMarkState::Open);
        let running = open.is_some_and(|pr| pr.checks_state == PrChecksState::Running);
        let (said, tone) = match blocked {
            Some(_) => ("Can't merge from here", c.muted_foreground),
            None => status(look, pr),
        };
        let title = self
            .words(&self.title, type_::medium(type_::CHAT), c.foreground, Some("title"))
            .truncate();
        let mut line = row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(state_icon(look, pr))
            .child(self.number(format!("#{}", self.card.number), true));
        if running || !said.is_empty() {
            line = line.child(self.dot());
        }
        if running {
            // The card's is the pull request panel's, a line of 2.
            line = line.child(checks_running(look, 14.0).icon_stroke_scale(1.0));
        }
        if !said.is_empty() {
            let words = text(said).font(type_::UI).color(tone).selectable(true);
            let words = match blocked {
                Some(why) => words.key(self.key("blocked")).help(why).help_delay(TITLE_DELAY),
                None => words,
            };
            // The running work is what gives way when the line runs out.
            line = line.child(if tasks.is_empty() {
                words.truncate().shrink()
            } else {
                words
            });
        }
        if !tasks.is_empty() {
            line = line.child(self.dot()).children(self.running(tasks));
        }
        // Dark draws the edge inside the card's own box, as CSS's border takes room.
        let edge = if look.dark { 0.5 } else { 0.0 };
        let e = row()
            .padding(14.0 + edge)
            .gap(10.0)
            .items_center()
            .child(self.face(28.0, self.key("face"), Some(format!("Open {}", self.title))))
            .child(
                col()
                    .key(self.key("words"))
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .items_start()
                    .child(self.opens(title, "title"))
                    .child(line),
            )
            .children(control);
        // Default's dark has a full ring in its shadow instead (`.merge-card`).
        if look.dark && look.palette != Palette::Default {
            e.border(0.5, fade(c.border, 0.5))
        } else {
            e
        }
    }

    fn compact(&self, pr: Option<&PrMark>, merged: bool, tasks: &[BackgroundTask], control: Option<El>) -> El {
        let look = self.app.look();
        let c = &look.c;
        let number = match merged {
            true => format!("Merged #{}", self.card.number),
            false => format!("#{}", self.card.number),
        };
        let title = kit::swept(text(self.title.clone()))
            .cursor(Cursor::Pointer)
            .font(type_::UI)
            .color(c.muted_foreground)
            .group_color(c.foreground)
            .truncate()
            .shrink();
        let title = row()
            .gap(6.0)
            .items_center()
            .shrink()
            .hover_group()
            .child(self.face(16.0, self.key("small-face"), None))
            .child(title);
        row()
            .max_w_full()
            .gap(6.0)
            .items_center()
            .child(state_icon(look, pr))
            .child(self.number(number, false))
            .child(self.dot())
            .child(self.opens(title, "title"))
            .children(self.running(tasks))
            .children(control)
    }

    fn dot(&self) -> El {
        text("·")
            .selectable(true)
            .font(type_::UI)
            .color(self.app.look().c.muted_foreground)
            .a11y_hidden()
    }

    /// The task's face, a button of its own where it is `named`.
    fn face(&self, size: f32, key: String, named: Option<String>) -> El {
        let look = self.app.look();
        let face = faces::bot_face(look, &Avatar::seeded(&self.card.task), size, Mood::Idle);
        match named {
            Some(name) => self.opens(row().child(face).label(name), "face"),
            None => face.key(key),
        }
    }

    /// Makes `e` open the task: beside a bot's chat, or in its place on ⌘-click.
    fn opens(&self, e: El, part: &str) -> El {
        let (task, bot) = (self.card.task.clone(), self.bot);
        let e = e.key(self.key(part)).role("button").cursor(Cursor::Pointer);
        let e = e.click_slop(kit::STRAY);
        kit::focus_ring(self.app.look(), e).on_press(move |app: &mut App, tx: &mut Tx| {
            let (id, alone) = (task.clone(), tx.mods().cmd);
            let open = match bot {
                true => Action::OpenTask { id, alone },
                false => Action::Open(id),
            };
            app.act(open, tx);
        })
    }

    /// The pull request's number, which opens it: here on a click, in the
    /// system's browser on ⌘-click.
    fn number(&self, said: String, underlines: bool) -> El {
        let c = &self.app.look().c;
        let name = said.clone();
        let words = self.words(&said, type_::UI, c.muted_foreground, underlines.then_some("number"));
        let url = self.card.url.clone();
        let e = words
            .font_features([(*b"tnum", 1)])
            .group_color(c.foreground)
            .hover_group()
            .key(self.key("number"))
            .role("button")
            .label(name)
            .click_slop(kit::STRAY);
        kit::focus_ring(self.app.look(), e).on_press(move |app: &mut App, tx: &mut Tx| {
            open_link(app, &url, tx);
        })
    }

    /// Words, underlined while the pointer is on them where `hover` names them.
    fn words(&self, said: &str, font: TextStyle, ink: Color, hover: Option<&str>) -> El {
        let e = kit::swept(text(said.to_string())).cursor(Cursor::Pointer);
        let e = e.font(font).color(ink);
        let Some(key) = hover.map(|part| self.key(part)) else {
            return e;
        };
        let lit = state(self.app).hover.as_ref() == Some(&key);
        let e = if lit {
            let ink = self.app.look().c.foreground;
            e.color(ink)
                .text_decoration(TextDecoration::underline(0..said.len()).color(ink))
        } else {
            e
        };
        e.on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            let hover = &mut app.part_mut::<State>().hover;
            if on {
                *hover = Some(key.clone());
            } else if hover.as_ref() == Some(&key) {
                *hover = None;
            }
        })
    }

    /// The orb and what the task left running. Said, never enforced: merging
    /// over it is the reader's call.
    fn running(&self, tasks: &[BackgroundTask]) -> Option<El> {
        let look = self.app.look();
        let label = running_label(tasks)?;
        let words = text(label)
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .truncate()
            .shrink();
        let e = row()
            .key(self.key("running"))
            .gap(6.0)
            .items_center()
            .shrink()
            .radius(radius::SM)
            .child(faces::orb(look, 12.0).label("Background work running"))
            .child(words);
        // One job is named already. Focus opens the list as hover does, so the
        // names never need a mouse.
        if tasks.len() < 2 {
            return Some(e);
        }
        let mut names = tasks.iter().map(|t| t.description.trim()).filter(|n| !n.is_empty());
        let first = names.next().map(str::to_string);
        let e =
            kit::focus_ring(look, e.focusable(true)).help(first.unwrap_or_else(|| format!("{} running", tasks.len())));
        Some(names.fold(e, |e, name| e.help_row(name)))
    }
}

/// Dray's own browser on a click, the system's on ⌘-click.
pub fn open_link(app: &mut App, url: &str, tx: &mut Tx) {
    if !tx.mods().cmd {
        return app.act(Action::OpenUrl(url.into()), tx);
    }
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open {url}: {e:?}");
    }
}

/// `None` is a pull request not read yet, drawn open.
fn state_icon(look: &Theme, pr: Option<&PrMark>) -> El {
    let mark = pr.map_or_else(|| icons::PrMark::new("OPEN", false, None), icons::PrMark::of);
    mark.icon(look, 14.0, 1.5)
}
