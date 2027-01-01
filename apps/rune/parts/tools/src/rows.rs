//! The lines of the chat's tool calls: one call, a run of them, a subagent, and
//! the call still being written.

use std::hash::Hash;

use rune::{Cursor, El, Span, TextStyle, Tx, col, memo, rich, row, text};
use ui_base::dray_core::events::{AgentEventPayload as P, FileEdit, ImageRef, ToolType};
use ui_base::faces::{Orb, OrbState};
use ui_base::kit::{self, Look, STRAY, fold_chevron, swept};
use ui_base::theme::fade;
use ui_base::turns::{Event, Item, Run, ToolGroup, Transcript, streaming::arriving, thin::is_cut, tools};
use ui_base::{Action, App, opens, type_};
use ui_code::{Counts, edit_sides};
use ui_markdown::{Whose, file_link};
use ui_pictures::{Picture, Root, Side, image_row};

use crate::call::{Call, Face, Row, basename, read};
use crate::{GAP, State, ask, bodies};

const MONO: TextStyle = type_::CHAT.mono();

/// The arrow's room, kept where there is nothing to open: a row must not move
/// as it gains one.
fn no_chevron() -> El {
    rune::el().size(12.0, 12.0)
}

/// Words in the row's own mono, cut where there is no room for them. HTML draws
/// a run of spaces and newlines as one space.
fn mono(words: &str, ink: rune::Color) -> El {
    swept(text(words.split_whitespace().collect::<Vec<_>>().join(" ")))
        .font(MONO)
        .color(ink)
        .truncate()
        .shrink()
}

/// `+3 -1`. A side with no lines is left out.
fn counts(look: &Look, changes: Counts) -> El {
    let side = |sign: char, n: usize| match n {
        0 => String::new(),
        n => format!("{sign}{n}"),
    };
    let (add, cut) = (side('+', changes.added), side('-', changes.removed));
    let gap = if add.is_empty() || cut.is_empty() { "" } else { " " };
    let words = format!("{add}{gap}{cut}");
    let split = add.len();
    let spans = vec![
        Span::new(0, split).color(look.c.accent_add),
        Span::new(split, words.len()).color(look.c.destructive),
    ];
    swept(rich(words, spans)).font(MONO)
}

/// A file by its name: opens in the app, or with cmd held in the reader's editor.
fn file(whose: &Whose, path: &str, ink: rune::Color) -> El {
    swept(file_link(whose, path, None, basename(path), MONO, ink))
        .truncate()
        .shrink()
}

/// A run handed on: its label, settings and whole brief as one sentence, which
/// is one line until it is opened.
fn brief(look: &Look, key: &str, row_: &Row, open: bool) -> El {
    let c = &look.c;
    let ink = if row_.alarming {
        c.destructive
    } else {
        fade(c.foreground, 0.8)
    };
    let lit = row_.pending && !open;
    let mut words = String::new();
    let mut spans = Vec::new();
    // Two spaces: React's one, and the 4px it puts beside it.
    let mut add = |s: &str, span: fn(Span) -> Span, ink| {
        if s.is_empty() {
            return;
        }
        if !words.is_empty() {
            words.push_str("  ");
        }
        let from = words.len();
        words.push_str(s);
        spans.push(span(Span::new(from, words.len()).color(ink)));
    };
    let label = row_.label.as_deref().unwrap_or_default();
    if !lit {
        add(label, |s| s, ink);
    }
    add(&row_.settings, Span::mono, fade(c.muted_foreground, 0.7));
    let quiet = if row_.label.is_none() && row_.alarming {
        c.destructive
    } else {
        c.muted_foreground
    };
    add(row_.summary.as_deref().unwrap_or_default(), Span::mono, quiet);
    let flow = swept(rich(words, spans)).font(type_::CHAT).shrink().min_w(0.0);
    if open {
        return flow.wrap_anywhere();
    }
    // Only whole lines can shimmer, so the label stands beside the rest of its own.
    let light = (lit && !label.is_empty()).then(|| row().child(kit::shimmer(look, key, label, type_::CHAT)));
    row()
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .children(light)
        .child(flow.truncate())
}

/// The words of a row: its label and what it acted on.
fn words(look: &Look, whose: &Whose, key: &str, row_: &Row, open: bool) -> Vec<El> {
    let c = &look.c;
    if row_.face == Face::Brief {
        return vec![brief(look, key, row_, open)];
    }
    let mut out = Vec::new();
    if let Some(label) = &row_.label {
        out.push(if row_.pending {
            row().child(kit::shimmer(look, key, label, type_::CHAT))
        } else {
            let ink = if row_.alarming {
                c.destructive
            } else {
                fade(c.foreground, 0.8)
            };
            swept(text(label.clone())).font(type_::CHAT).color(ink)
        });
    }
    let Some(summary) = &row_.summary else {
        return out;
    };
    // Without its label the summary is the row, and says what the label would.
    let bare = row_.label.is_none();
    let ink = if bare && row_.alarming {
        c.destructive
    } else {
        c.muted_foreground
    };
    let e = match &row_.face {
        Face::File(path) if bare && row_.pending => kit::shimmer(look, key, basename(path), MONO),
        _ if bare && row_.pending => kit::shimmer(look, key, summary, MONO),
        Face::File(path) => file(whose, path, ink),
        Face::Named(server, method) => {
            let dim = Span::new(0, server.len()).color(fade(c.muted_foreground, 0.6));
            let e = swept(rich(format!("{server} {method}"), vec![dim]));
            e.font(MONO).color(ink).truncate().shrink()
        }
        _ => mono(summary.as_ref(), ink),
    };
    out.push(match &row_.help {
        Some(help) if !matches!(row_.face, Face::File(_)) => e.help(help.clone()),
        _ => e,
    });
    out
}

fn head(look: &Look, whose: &Whose, key: &str, row_: &Row, open: bool) -> El {
    let c = &look.c;
    let tall = open && row_.face == Face::Brief;
    let exit = row_.exit.map(|code| {
        let ink = if row_.alarming {
            c.destructive
        } else {
            c.muted_foreground
        };
        let words = swept(text(format!("exit {code}"))).font(type_::CHAT).color(ink);
        row().grow(1.0).justify_end().child(words)
    });
    let head = row()
        .key("head")
        .w_full()
        .gap(8.0)
        .children(row_.orb.then(|| Orb::new(OrbState::Gyro).el(look)))
        .children(words(look, whose, key, row_, open))
        .children(row_.changes.map(|n| counts(look, n)))
        .child(if row_.opens {
            fold_chevron(look, open)
        } else {
            no_chevron()
        })
        .children(exit);
    if tall { head.items_start() } else { head.items_center() }
}

/// How a call is drawn where it stands.
#[derive(Clone, Copy, Default)]
pub struct How {
    /// In a group, whose header says the label.
    pub bare: bool,
    /// Open until the reader shuts it.
    pub opened: bool,
}

/// One call. `within` is the row it stands in, so the reader's own opens in a
/// group are that group's.
pub fn call(app: &App, session: &str, turns: &Transcript, event: &Event, within: &str, how: How) -> Option<El> {
    let P::ToolCallStarted { call_id, .. } = &event.payload else {
        return None;
    };
    let key = format!("{within}{}", event.id);
    let id = key.replace('/', ":");
    let state = app.part::<State>()?;
    let open = state.is_open(&key, how.opened);
    let look = app.look();
    let build = || {
        let edits = turns.edits(call_id).filter(|_| event.subagent.is_none());
        let call = Call::new(event, turns.result(call_id), edits.unwrap_or_default())?;
        Some(one(app, session, event, &call, &key, open, how.bare))
    };
    let stamp = turns.item_stamp(&Item::Event(event.clone()));
    let inside = open.then(|| inside(app, state));
    let shows = turns.result(call_id).is_some_and(|r| !r.images.is_empty());
    let pictures = shows.then(|| ui_pictures::version(app));
    let version = (look.version(), stamp, how.bare, inside, pictures);
    Some(memo(id.as_str(), version, || build().unwrap_or_else(rune::el)))
}

/// The pictures a call came back with, which show without the row being opened.
fn pictures(app: &App, session: &str, event: &Event, key: &str, images: &[ImageRef]) -> Option<El> {
    let server = app.store.server_of(session);
    let shown: Vec<_> = images.iter().filter_map(Picture::of).map(|p| p.on(server)).collect();
    let id = format!("{}:made", key.replace('/', ":"));
    image_row(app, &id, Root::of(session, event).as_ref(), &shown, Side::Returned)
}

/// What an open row draws from besides its call: the code theme, colours still
/// being worked out, and what the reader opened.
fn inside(app: &App, state: &State) -> impl Hash + use<> {
    (bodies::code(app).version(), ui_code::version(), state.touched)
}

/// The edits of a patch no call made, which have no row to stand under.
pub fn patch(app: &App, stamp: u64, key: &str, edits: &[FileEdit]) -> Option<El> {
    let version = (app.look().version(), stamp, inside(app, app.part::<State>()?));
    let id = format!("patch:{key}");
    Some(memo(id, version, || {
        bodies::file_edits(app, key, edits).unwrap_or_else(rune::el)
    }))
}

fn one(app: &App, session: &str, event: &Event, call: &Call, key: &str, open: bool, bare: bool) -> El {
    let look = app.look();
    let state = app.part::<State>().expect("made in init");
    let row_ = read(call, bare, |sides| state.count(&event.id, sides));
    let whose = Whose {
        session: Some(session.into()),
        cwd: app.store.session(session).map(|s| s.cwd.clone()),
        local: true,
        open: None,
    };
    let head = head(look, &whose, key, &row_, open);
    let id = call.id.to_string();
    let head = if row_.opens {
        let said = [row_.label.as_deref(), row_.summary.as_deref()];
        let (of, session, cut) = (key.to_string(), session.to_string(), call.cut());
        let id = id.clone();
        let head = head
            .role("button")
            .label(said.into_iter().flatten().collect::<Vec<_>>().join(" "))
            .expanded(open)
            .cursor(Cursor::Default)
            .click_slop(STRAY)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.part_mut::<State>().set_open(&of, !open);
                opens(app, tx);
                if cut && !open {
                    ask(app, &session, [id.clone()]);
                }
            });
        kit::focus_ring(look, head)
    } else {
        head
    };
    let bodies = (open && !call.cut())
        .then(|| row_.body.iter().enumerate())
        .into_iter()
        .flatten()
        .filter_map(|(i, body)| Some(bodies::draw(app, key, body)?.key(format!("body-{i}"))));
    let drawn = col()
        .key(key.replace('/', ":"))
        .w_full()
        .gap(GAP)
        .hover_group_pointer()
        .child(head)
        .children(pictures(app, session, event, key, row_.images))
        .children(row_.todos.as_ref().map(|t| kit::todo_list(look, t, false)))
        .children(bodies);
    if !call.wants_whole(open) {
        return drawn;
    }
    let session = session.to_string();
    drawn.on_mount(move |app: &mut App, _: &mut Tx| ask(app, &session, [id.clone()]))
}

/// The edits of a group a first read cut, which its header needs whole.
fn cut_edits(group: &ToolGroup) -> Vec<String> {
    let cut = group.calls.iter().filter_map(|e| match &e.payload {
        P::ToolCallStarted {
            call_id,
            tool_type: ToolType::FileEdit,
            input,
            ..
        } if is_cut(input) => Some(call_id.clone()),
        _ => None,
    });
    cut.collect()
}

/// What every edit in the group changed. `None` while any is not all there: a
/// sum over fragments is a wrong figure.
fn total(state: &State, group: &ToolGroup) -> Option<Counts> {
    let mut all = Counts::default();
    for event in &group.calls {
        let P::ToolCallStarted {
            tool_type: ToolType::FileEdit,
            input,
            raw_input: None,
            ..
        } = &event.payload
        else {
            continue;
        };
        if is_cut(input) {
            return None;
        }
        if let Some(sides) = edit_sides(input) {
            let one = state.count(&event.id, &sides);
            all.added += one.added;
            all.removed += one.removed;
        }
    }
    (all.added + all.removed > 0).then_some(all)
}

/// A run of calls to one tool, behind one line (`ToolGroupRow.tsx`).
pub fn group(app: &App, session: &str, turns: &Transcript, item: &Item, group: &ToolGroup) -> Option<El> {
    let state = app.part::<State>()?;
    let open = state.is_open(&group.key, false);
    let look = app.look();
    let version = (look.version(), turns.item_stamp(item), open);
    let id = format!("{}:head", group.key);
    let head = memo(id.as_str(), version, || {
        group_head(look, session, turns, group, total(state, group), open).key(id.clone())
    });
    let within = format!("{}/", group.key);
    let calls = open.then(|| {
        let how = How {
            bare: true,
            opened: false,
        };
        let one = |e: &Event| call(app, session, turns, e, &within, how);
        col()
            .key("calls")
            .w_full()
            .gap(GAP)
            .pl(13.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], fade(look.c.border, 0.6))
            .children(group.calls.iter().filter_map(one))
    });
    Some(
        col()
            .key(format!("group-{}", group.key))
            .w_full()
            .gap(GAP)
            .child(head)
            .children(calls),
    )
}

fn group_head(
    look: &Look,
    session: &str,
    turns: &Transcript,
    group: &ToolGroup,
    changes: Option<Counts>,
    open: bool,
) -> El {
    let c = &look.c;
    let waits = |e: &Event| matches!(&e.payload, P::ToolCallStarted { call_id, .. } if turns.result(call_id).is_none());
    let pending = group.calls.iter().any(waits);
    let label = match &group.target {
        Some(_) => tools::group_verb(&group.name, pending),
        None => tools::group_label(&group.name, group.targets, pending),
    };
    let quiet = |s: String| swept(text(s)).font(type_::CHAT).color(c.muted_foreground);
    let many = (group.calls.len() > group.targets).then(|| format!("{} calls", group.calls.len()));
    let (key, cut, of) = (group.key.clone(), cut_edits(group), session.to_string());
    let said = [Some(&label), group.target.as_ref(), many.as_ref()];
    let head = row()
        .role("button")
        .label(said.into_iter().flatten().cloned().collect::<Vec<_>>().join(" "))
        .expanded(open)
        .hover_group_pointer()
        .cursor(Cursor::Default)
        .click_slop(STRAY)
        .w_full()
        .gap(8.0)
        .items_center()
        .child(if pending {
            row().child(kit::shimmer(look, &group.key, &label, type_::CHAT))
        } else {
            quiet(label)
        })
        .children(group.target.as_ref().map(|t| mono(t, c.muted_foreground)))
        .children(many.map(quiet))
        .children(changes.map(|n| counts(look, n)))
        .child(fold_chevron(look, open))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.part_mut::<State>().set_open(&key, !open);
            opens(app, tx);
        });
    let head = kit::focus_ring(look, head);
    if cut.is_empty() {
        return head;
    }
    head.on_mount(move |app: &mut App, _: &mut Tx| ask(app, &of, cut.clone()))
}

/// A subagent's place in the chat: a line, which opens its own (`SubagentRow.tsx`).
pub fn run(app: &App, session: &str, run: &Run) -> El {
    let look = app.look();
    let c = &look.c;
    let now = if run.done { &None } else { &run.status };
    let detail = [now, &run.description, &run.label].into_iter().flatten().next();
    let detail = detail.map_or("Subagent", String::as_str);
    // One in the background is nobody's wait: a dev server would shimmer for good.
    let running = !run.done && !run.background;
    let locked = run.has_tab() && !run.can_open();
    let cursor = if locked { Cursor::Default } else { Cursor::Pointer };
    let settings = run.spawn.as_ref().and_then(|e| match &e.payload {
        P::ToolCallStarted { input, .. } => Some(tools::run_settings(input)),
        _ => None,
    });
    let settings = settings.filter(|s| !s.is_empty());
    let line = row()
        .key(format!("run-{}", run.id))
        .w_full()
        .gap(8.0)
        .items_center()
        .children(running.then(|| Orb::new(OrbState::Gyro).el(look)))
        .child(if running {
            kit::shimmer(look, &run.id, detail, type_::CHAT)
        } else {
            swept(text(detail))
                .cursor(cursor)
                .font(type_::CHAT)
                .color(c.muted_foreground)
                .truncate()
                .shrink()
        })
        .children(settings.map(|s| {
            let words = swept(text(s)).cursor(cursor);
            words.font(MONO).color(fade(c.muted_foreground, 0.7))
        }));
    if locked {
        return line;
    }
    let (session, id) = (session.to_string(), run.id.clone());
    let line = line
        .role("button")
        .label(detail.to_string())
        .hover_group_pointer()
        .cursor(cursor)
        .click_slop(STRAY)
        .child(fold_chevron(look, false))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let (session, run) = (session.clone(), id.clone());
            app.act(Action::OpenRun { session, run }, tx);
        });
    kit::focus_ring(look, line)
}

/// A call still being written (`StreamingToolCall.tsx`), in the shape its row
/// will have, so nothing moves as that takes its place.
pub fn live(app: &App, name: &str, json: &str) -> El {
    let look = app.look();
    // Read again only as more arrives: the text is all of a file by its end.
    let version = (look.version(), name.to_string(), json.len());
    memo("writing", version, || writing(look, name, json))
}

fn writing(look: &Look, name: &str, json: &str) -> El {
    let now = arriving(name, json);
    let label = match &now.target {
        Some(_) => tools::label(name, true),
        None => tools::streaming_label(name),
    };
    let added = now.added.filter(|n| *n > 0);
    let changes = added.map(|added| Counts { added, removed: 0 });
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(row().child(kit::shimmer(look, "writing", &label, type_::CHAT)))
        .children(now.target.map(|t| mono(&t, look.c.muted_foreground)))
        .children(changes.map(|n| counts(look, n)))
        .child(no_chevron())
}
