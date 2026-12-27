//! The list (`SubagentPanel.tsx`): two titled sections, flat rows.

use rune::{Cursor, El, Span, TextStyle, Tx, col, el, icon, rich, row, text};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::kit::{self, Button, Size, Variant};
use ui_base::store::time::relative;
use ui_base::turns::{Run, listed_runs, tools};
use ui_base::{App, faces, fade, json, radius, type_};

use crate::{State, event, has_row, live, of_bot, open_tab};

/// Both sections, newest first in each, or `None` where neither has a row.
pub fn draw(app: &App, session: &str) -> Option<El> {
    if of_bot(app, session) {
        return None;
    }
    let transcript = app.transcript(session)?;
    let runs = listed_runs(transcript.runs(), app.runs.expanded.as_deref());
    if runs.is_empty() {
        return None;
    }
    let (shells, agents): (Vec<_>, Vec<_>) = runs.into_iter().partition(|r| r.is_shell());
    let sections = [("Subagents", agents), ("Background tasks", shells)];
    Some(
        col().key("runs").w_full().instant_changes().children(
            sections
                .into_iter()
                .filter(|(_, runs)| !runs.is_empty())
                .map(|(title, runs)| section(app, session, title, &runs)),
        ),
    )
}

fn section(app: &App, session: &str, title: &str, runs: &[&Run]) -> El {
    let count = (runs.len() > 1).then(|| runs.len().to_string());
    let tasks: Vec<_> = runs.iter().filter_map(|r| stoppable(app, session, r)).collect();
    let heading = kit::section_heading(app.look(), title, count).children(stop_all(app, session, &tasks));
    let rows = runs.iter().map(|r| run_row(app, session, r, None));
    col()
        .key(title)
        .w_full()
        .child(heading)
        .child(col().w_full().gap(2.0).px(4.0).pb(8.0).children(rows))
}

/// The task to name in a stop, while the harness still holds one. A run's own
/// id would be answered with success and stop nothing.
pub fn stoppable<'a>(app: &App, session: &str, run: &'a Run) -> Option<&'a str> {
    run.task_id.as_deref().filter(|_| !run.done && live(app, session))
}

pub fn stop(app: &mut App, session: &str, task: &str) {
    app.send("stop_task", json!({ "sessionId": session, "taskId": task }));
}

/// Only over two or more: with one, the row's own button is the whole job.
fn stop_all(app: &App, session: &str, tasks: &[&str]) -> Option<El> {
    if tasks.len() < 2 {
        return None;
    }
    let look = app.look();
    let tasks: Vec<String> = tasks.iter().map(|t| t.to_string()).collect();
    let session = session.to_string();
    let words = text("Stop all")
        .font(type_::medium(type_::UI))
        .color(look.c.muted_foreground)
        .group_color(look.c.foreground);
    let button = Button::new("stop-all")
        .name("Stop all")
        .trailing(words)
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .build(look)
        // Out by its own padding, so the words end on the rows' edge, and no
        // taller than the title beside it.
        .my(-4.0)
        .mr(-8.0)
        .on_press(move |app: &mut App| tasks.iter().for_each(|t| stop(app, &session, t)));
    Some(row().grow(1.0).justify_end().child(button))
}

pub fn row_key(run: &str) -> String {
    format!("run/{run}")
}

/// One run. A subagent opens its conversation as a tab; a shell, or a subagent
/// whose session has no row for a tab, opens in place.
pub fn run_row(app: &App, session: &str, run: &Run, at: Option<&str>) -> El {
    let look = app.look();
    let c = &look.c;
    let shell = run.is_shell();
    let transcript = app.transcript(session);
    // One read off the log alone has nothing here to open a tab on.
    let held = transcript.as_ref().is_some_and(|t| t.run(&run.id).is_some());
    let locked = run.has_tab() && !run.can_open();
    let opens = held && run.can_open() && has_row(app, session);
    let expands = !opens && !locked && has_content(run);
    let open = app.runs.expanded.as_deref() == Some(&run.id);
    let task = stoppable(app, session, run);
    let key = row_key(&run.id);

    let bare = !shell && run.spawn.as_ref().is_some_and(|e| e.harness == Harness::Fx);
    let tight = bare || (!shell && run.done);
    let mut press = row()
        .key("open")
        .role("button")
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .radius(radius::LG)
        .cursor(Cursor::Default)
        .pl(8.0)
        .pr(if task.is_some() { 4.0 } else { 10.0 })
        .py(if tight { 4.0 } else { 6.0 })
        .child(mark(app, run, shell))
        .child(words(app, run, shell))
        .children(end(app, run, at, opens, expands.then_some(open)));
    if opens || expands {
        let (session, id) = (session.to_string(), run.id.clone());
        press = kit::focus_ring(look, press).on_press(move |app: &mut App| {
            if opens {
                open_tab(app, &session, &id);
            } else {
                app.runs.expanded = (!open).then(|| id.clone());
            }
        });
    } else {
        press = press.disabled(true);
    }

    let stop_button = task.map(|task| {
        let (session, task) = (session.to_string(), task.to_string());
        // lucide's square with its line filled in: 10 of the glyph's 12 points.
        let square = el()
            .size(10.0, 10.0)
            .radius(1.5)
            .fill(c.muted_foreground)
            .group_fill(c.foreground);
        Button::new("stop")
            .name(if shell { "Stop this task" } else { "Stop this subagent" })
            .trailing(square)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .build(look)
            .mr(6.0)
            .on_press(move |app: &mut App| stop(app, &session, &task))
    });

    let mut e = col()
        .key(key.clone())
        .w_full()
        .radius(radius::LG)
        // The page opens and swaps at once; only its colours and marks ease.
        .instant_changes()
        .hover_group_pointer()
        .child(row().w_full().items_center().child(press).children(stop_button));
    if opens || expands {
        e = e.hover_fill(fade(look.var("--sidebar-accent"), 0.5));
    }
    if opens && at.is_some() {
        let id = run.id.clone();
        e = e.on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            let hovered = &mut app.part_mut::<State>().hovered;
            if on {
                *hovered = Some(id.clone());
            } else if hovered.as_ref() == Some(&id) {
                *hovered = None;
            }
        });
    }
    if open {
        // Mounts as the run opens, wherever it was opened from: the row a press
        // in the chat opened is routinely off screen.
        let seen = move |_: &mut App, tx: &mut Tx| {
            tx.instant();
            tx.scroll_into_view(key.clone());
        };
        e = e.child(el().key("opened").absolute(0.0, 0.0).size(0.0, 0.0).on_mount(seen));
    }
    e.children((open && expands).then(|| body(app, session, run)))
}

/// The terminal glyph, the working orb, or a check once a subagent is done.
fn mark(app: &App, run: &Run, shell: bool) -> El {
    let look = app.look();
    let glyph = |i, size, name: &str| icon(i, size).color(look.c.muted_foreground).role("img").label(name);
    let mark = if shell {
        glyph(&lucide::SQUARE_TERMINAL, 16.0, "Shell")
    } else if run.done {
        glyph(&lucide::CHECK, 14.0, "Done")
    } else {
        faces::orb(look, 20.0)
    };
    row().key("mark").size(20.0, 20.0).center().child(mark)
}

fn words(app: &App, run: &Run, shell: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let named = run.description.as_ref().or(run.label.as_ref());
    let title = named.map_or(if shell { "Background task" } else { "Subagent" }, String::as_str);
    let line = |ink| text(title).font(type_::UI).color(ink).truncate().min_w(0.0);
    let title = if run.done {
        line(c.muted_foreground)
    } else if shell {
        kit::shimmer(look, &run.id, title, type_::UI)
    } else {
        line(look.var("--sidebar-foreground"))
    };
    let settings = run.spawn.as_ref().and_then(event::input).map(tools::run_settings);
    let settings = settings.filter(|s| !s.is_empty()).map(|s| {
        text(s)
            .font(type_::UI.mono())
            .color(fade(c.muted_foreground, 0.7))
            .ml(6.0)
    });
    let step = run.status.as_ref().filter(|s| !shell && !run.done && !s.is_empty());
    col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .child(row().w_full().min_w(0.0).child(title).children(settings))
        .children(step.map(|s| {
            row()
                .w_full()
                .min_w(0.0)
                .child(kit::shimmer(look, &run.id, s, type_::XS))
        }))
}

/// What a press does, said on hover: an arrow opens a tab, a chevron opens the
/// row and stays while it is open. `open` is `None` where the row does not expand.
fn end(app: &App, run: &Run, at: Option<&str>, opens: bool, open: Option<bool>) -> Vec<El> {
    let c = &app.look().c;
    let hovered = app.part::<State>().and_then(|s| s.hovered.as_ref()) == Some(&run.id);
    let mut out = Vec::new();
    if let Some(at) = at.filter(|_| !(opens && hovered)) {
        let font = TextStyle {
            features: "'tnum' 1",
            ..type_::XS
        };
        out.push(text(relative(at, app.now)).font(font).color(c.muted_foreground));
    }
    if opens {
        let arrow = icon(&lucide::ARROW_UP_RIGHT, 14.0).color(c.muted_foreground);
        match at {
            None => out.push(arrow.group_opacity(0.0, 1.0).animated_changes()),
            Some(_) => out.extend(hovered.then_some(arrow)),
        }
    } else if let Some(open) = open {
        let chevron = icon(&lucide::CHEVRON_RIGHT, 14.0).color(c.muted_foreground);
        let chevron = if open {
            chevron.rotate(std::f32::consts::FRAC_PI_2)
        } else {
            chevron.group_opacity(0.0, 1.0)
        };
        out.push(chevron.rotate_motion(kit::TRANSITION).animated_changes());
    }
    out
}

/// The command a background shell was started with.
fn command(run: &Run) -> Option<&str> {
    let command = event::input(run.spawn.as_ref()?)?["command"].as_str()?;
    (run.is_shell() && !command.trim().is_empty()).then_some(command)
}

/// Whether the spawning call briefs its agent. Codex's carries a name and
/// nothing else, which the row above already reads.
fn has_brief(run: &Run) -> bool {
    run.spawn.as_ref().and_then(event::input).is_some_and(|input| {
        input["prompt"].as_str().is_some_and(|p| !p.trim().is_empty()) || tools::subagent_brief(input).is_some()
    })
}

fn has_content(run: &Run) -> bool {
    command(run).is_some() || !run.events.is_empty() || has_brief(run)
}

fn body(app: &App, session: &str, run: &Run) -> El {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--sidebar-foreground");
    // Under the title, past the mark and its gap.
    let body = col().key("body").w_full().gap(8.0).pl(36.0).pr(10.0).pb(8.0);
    if let Some(command) = command(run) {
        let line = rich(format!("$ {command}"), vec![Span::new(0, 2).color(c.muted_foreground)])
            .font(type_::XS.mono())
            .color(ink)
            .wrap_anywhere()
            .shrink()
            .selectable(true);
        let well = el()
            .w_full()
            .px(8.0)
            .py(6.0)
            .radius(radius::MD)
            .fill(fade(c.muted, 0.7))
            .child(line);
        return body.child(well);
    }
    let Some(transcript) = app.transcript(session) else {
        return body;
    };
    let brief = run
        .spawn
        .as_ref()
        .and_then(event::input)
        .and_then(tools::subagent_brief);
    let first = match (brief, &run.spawn) {
        (Some(brief), _) => {
            let words = text(brief.task).font(type_::UI).color(ink);
            Some(words.wrap().selectable(true))
        }
        (None, Some(call)) if has_brief(run) => Some(event::spawn(app, session, &transcript, call)),
        _ => None,
    };
    let events = run.events.iter().filter(|e| ui_base::turns::draws_row(e));
    ui_markdown::copies_whole(body.selection_group(true))
        .children(first)
        .children(events.map(|e| event::draw(app, session, &transcript, e).key(e.id.as_str())))
}
