//! "Subagents" and "Background tasks" under a bot's task list. The rows are
//! `SubagentPanel.tsx`'s, drawn here until the runs part shares its own.

use rune::{Color, Cursor, El, Icon, Tx, col, icon, row, text};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::dray_core::harness::Harness;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring, shimmer, spinner};
use ui_base::store::time;
use ui_base::turns::{Event, Item, Run, tools};
use ui_base::{Action, App, PanelTab, Place, Value, faces, fade, radius, type_};

use crate::COUNT;
use crate::runs::{self, Listed, Runs, Sections};

/// Lucide's square filled as well as stroked, as `fill-current` draws it.
static STOP: Icon = Icon::svg(
    "lucide-square-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"></rect></svg>"##,
);

/// The rows both sections draw with.
struct Rows<'a> {
    app: &'a App,
    session: &'a str,
    state: &'a Runs,
    /// Whether a child is there to stop anything with.
    live: bool,
}

pub fn section(app: &App, session: &str) -> Option<El> {
    let state = runs::of(app, session)?;
    let Sections {
        running,
        finished,
        shells,
        more,
    } = runs::sections(app, session);
    let rows = Rows {
        app,
        session,
        state,
        live: runs::live(app, session),
    };
    let look = app.look();
    let mut out = col().key("runs");
    if !running.is_empty() || !finished.is_empty() {
        let folds = !finished.is_empty();
        // With finished runs the count is those, folded under the chevron, and
        // a total is never known while pages remain.
        let count = match finished.len() {
            0 => (running.len() > 1).then(|| running.len().to_string()),
            n if more => Some(format!("{n}+")),
            n => Some(n.to_string()),
        };
        out = out.child(rows.heading("Subagents", count, folds.then_some(state.open), &running));
        if !running.is_empty() || state.open {
            let mut list = list().children(running.iter().map(|r| rows.row(r, None)));
            if state.open {
                list = list.children(finished.iter().map(|r| rows.row(r, r.run.last_at.as_deref())));
                if more {
                    list = list.child(load_more(look, state.loading));
                }
            }
            out = out.child(list);
        }
    }
    if !shells.is_empty() {
        let n = shells.iter().filter(|l| !l.run.done).count();
        let count = (n > 1).then(|| n.to_string());
        out = out
            .child(rows.heading("Background tasks", count, None, &shells))
            .child(list().children(shells.iter().map(|r| rows.row(r, None))));
    }
    Some(out)
}

fn list() -> El {
    col().gap(2.0).px(4.0).pb(8.0)
}

/// What a run is called: its description, its label, or what kind it is.
fn title(run: &Run) -> &str {
    let other = if run.is_shell() { "Background task" } else { "Subagent" };
    run.description.as_deref().or(run.label.as_deref()).unwrap_or(other)
}

fn spawn_input(run: &Run) -> Option<&Value> {
    match &run.spawn.as_ref()?.payload {
        P::ToolCallStarted { input, .. } => Some(input),
        _ => None,
    }
}

/// What a row opens onto in place, where it has no tab: why it was started,
/// then its own work.
struct Inside<'a> {
    told: Option<Told<'a>>,
    events: &'a [Event],
}

enum Told<'a> {
    /// The command a background shell was started with.
    Command(&'a str),
    /// The brief a harness nests in the call and says nothing more about.
    Brief(String),
    /// The spawning call's own row, which carries the prompt.
    Spawn,
}

fn inside(run: &Run) -> Option<Inside<'_>> {
    let input = spawn_input(run);
    let said = |key: &str| input?[key].as_str().filter(|s| !s.trim().is_empty());
    if let Some(command) = said("command").filter(|_| run.is_shell()) {
        return Some(Inside {
            told: Some(Told::Command(command)),
            events: &[],
        });
    }
    let brief = input.and_then(tools::subagent_brief);
    let told = brief
        .map(|b| Told::Brief(b.task))
        .or_else(|| said("prompt").map(|_| Told::Spawn));
    let events = &run.events[..];
    (told.is_some() || !events.is_empty()).then_some(Inside { told, events })
}

impl Rows<'_> {
    /// Only a run the harness still holds can be stopped: a dead child's tasks died with it.
    fn stops(&self, run: &Run) -> Option<String> {
        run.task_id.clone().filter(|_| self.live && !run.done)
    }

    /// A section's title, its count and its chevron, with Stop all at the far
    /// end over two rows or more that have a Stop of their own.
    fn heading(&self, title: &str, count: Option<String>, fold: Option<bool>, over: &[Listed]) -> El {
        let look = self.app.look();
        let c = &look.c;
        let ink = |e: El| {
            let e = e.color(c.muted_foreground);
            if fold.is_some() { e.group_color(c.foreground) } else { e }
        };
        let mut name = row()
            .gap(6.0)
            .items_center()
            .child(ink(text(title).font(type_::UI)))
            .children(count.map(|n| ink(text(n).font(COUNT))));
        if let Some(open) = fold {
            name = name.child(ink(chevron(open)));
        }
        let mut e = row().key(title).px(12.0).pt(16.0).pb(8.0).items_center().child(name);
        if let Some(open) = fold {
            let said = if open { "Hide" } else { "Show" };
            e = e
                .role("button")
                .label(format!("{said} completed subagents"))
                .expanded(open)
                .cursor(Cursor::Default)
                .hover_group()
                .on_press(|app: &mut App| {
                    let state = app.part_mut::<Runs>();
                    state.open = !state.open;
                });
        }
        let tasks: Vec<String> = over.iter().filter_map(|l| self.stops(&l.run)).collect();
        if tasks.len() > 1 {
            let session = self.session.to_string();
            let all = Button::new(format!("runs/stop-all/{title}"))
                .label("Stop all")
                .variant(Variant::Ghost)
                .size(Size::Xs)
                .ui_text()
                .muted()
                .build(look)
                .on_press(move |app: &mut App| {
                    for task in &tasks {
                        runs::stop(app, &session, task);
                    }
                });
            // Pulled out by its own padding, so the words end on the rows' edge.
            e = e.child(row().grow(1.0)).child(all.my(-4.0).mr(-8.0));
        }
        e
    }

    /// One run. A subagent opens its conversation as a tab; a shell expands
    /// onto the command it runs. `at` is when a finished one ended.
    fn row(&self, listed: &Listed, at: Option<&str>) -> El {
        let run = &listed.run;
        let look = self.app.look();
        let c = &look.c;
        let shell = run.is_shell();
        let open = self.state.selected.as_ref() == Some(&run.id);
        let opens = !listed.logged && run.can_open();
        // One whose tab waits for its end does nothing until then.
        let within = (!run.has_tab()).then(|| inside(run)).flatten();
        let settings = spawn_input(run).map(tools::run_settings).unwrap_or_default();
        let stop = self.stops(run);
        // fx publishes no handle for a child, so its rows never carry Stop.
        let bare = !shell && run.spawn.as_ref().is_some_and(|e| e.harness == Harness::Fx);

        let name = title(run);
        let name = match (run.done, shell) {
            (false, true) => shimmer(look, name, type_::UI),
            (done, _) => {
                let ink = if done {
                    c.muted_foreground
                } else {
                    look.var("--sidebar-foreground")
                };
                text(name.to_string()).font(type_::UI).color(ink).truncate()
            }
        };
        let mut line = row().min_w(0.0).child(name);
        if !settings.is_empty() {
            let settings = text(settings).font(type_::UI.mono());
            line = line.child(settings.color(fade(c.muted_foreground, 0.7)).ml(6.0));
        }
        let mut words = col().grow(1.0).min_w(0.0).child(line);
        if let Some(step) = run.status.as_deref().filter(|_| !shell && !run.done) {
            words = words.child(row().min_w(0.0).child(shimmer(look, step, type_::XS)));
        }

        let short = bare || (!shell && run.done);
        let id = run.id.clone();
        let mut face = row()
            .key(format!("run/{id}/open"))
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .pl(8.0)
            .pr(if stop.is_some() { 4.0 } else { 10.0 })
            .py(if short { 4.0 } else { 6.0 })
            .items_center()
            .child(self.mark(run))
            .child(words)
            .children(self.end(at, opens, within.is_some().then_some(open)));
        if opens || within.is_some() {
            let session = self.session.to_string();
            face = focus_ring(look, face.role("button").label(title(run)))
                .cursor(Cursor::Default)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    if opens {
                        let (session, run) = (session.clone(), id.clone());
                        app.act(Action::OpenRun { session, run }, tx);
                    } else {
                        let selected = &mut app.part_mut::<Runs>().selected;
                        *selected = (selected.as_ref() != Some(&id)).then(|| id.clone());
                        if selected.is_some() {
                            tx.scroll_into_view(row_key(&id));
                        }
                    }
                });
            if within.is_some() {
                face = face.expanded(open);
            }
        }
        let mut top = row().items_center().child(face);
        if let Some(task) = stop {
            let session = self.session.to_string();
            let button = Button::new(format!("run/{}/stop", run.id))
                .name(if shell { "Stop this task" } else { "Stop this subagent" })
                .icon(&STOP)
                .variant(Variant::Ghost)
                .size(Size::IconXs)
                .muted()
                .build(look)
                .on_press(move |app: &mut App| runs::stop(app, &session, &task));
            top = top.child(button.mr(6.0));
        }
        let mut e = col().key(row_key(&run.id)).radius(radius::LG).hover_group().child(top);
        if opens || within.is_some() {
            e = e.hover_fill(fade(look.var("--sidebar-accent"), 0.5));
        }
        e.children(within.filter(|_| open).map(|w| self.within(run, w)))
    }

    /// The terminal glyph, the working orb, or a check once a subagent is done,
    /// in a slot as wide as a bot task's face.
    fn mark(&self, run: &Run) -> El {
        let look = self.app.look();
        let ink = look.c.muted_foreground;
        let (glyph, said) = match (run.is_shell(), run.done) {
            (true, _) => (icon(&lucide::SQUARE_TERMINAL, 16.0).color(ink), "Shell"),
            (_, true) => (icon(&lucide::CHECK, 14.0).color(ink), "Done"),
            _ => (faces::orb(look, 20.0), "Working"),
        };
        row().size(20.0, 20.0).center().child(glyph.role("img").label(said))
    }

    /// What a click does, on hover: the arrow of a tab in place of the time, or
    /// the caret of a row that expands, which an open one keeps.
    fn end(&self, at: Option<&str>, opens: bool, expands: Option<bool>) -> Vec<El> {
        let ink = self.app.look().c.muted_foreground;
        let time = at.map(|at| {
            text(time::relative(at, self.app.now))
                .font(rune::TextStyle {
                    features: COUNT.features,
                    ..type_::XS
                })
                .color(ink)
        });
        if opens {
            let arrow = icon(&lucide::ARROW_UP_RIGHT, 14.0).color(ink).group_opacity(0.0, 1.0);
            return match time {
                Some(time) => {
                    let arrow = row()
                        .pin(None, Some(0.0), Some(0.0), Some(0.0))
                        .items_center()
                        .justify_end()
                        .child(arrow);
                    vec![row().child(time.group_opacity(1.0, 0.0)).child(arrow)]
                }
                None => vec![arrow],
            };
        }
        let caret = expands.map(|open| chevron(open).color(ink).group_opacity(open as u8 as f32, 1.0));
        time.into_iter().chain(caret).collect()
    }

    /// Under the row, on its title's line.
    fn within(&self, run: &Run, what: Inside) -> El {
        let look = self.app.look();
        let c = &look.c;
        let ink = look.var("--sidebar-foreground");
        let told = what.told.map(|told| match told {
            Told::Command(command) => {
                let said = text(format!("$ {command}"))
                    .font(type_::XS.mono())
                    .color(ink)
                    .color_spans_shared([rune::ColorSpan::new(0, 2, c.muted_foreground)].into())
                    .wrap_anywhere()
                    .selectable(true);
                let fill: Color = fade(c.muted, 0.7);
                col().px(8.0).py(6.0).radius(radius::MD).fill(fill).child(said)
            }
            Told::Brief(brief) => text(brief).font(type_::UI).color(ink).wrap().selectable(true),
            Told::Spawn => col().children(run.spawn.as_ref().and_then(|e| self.event(e))),
        });
        // Past the mark and its gap.
        let e = col().pl(36.0).pr(10.0).pb(8.0).gap(8.0).children(told);
        e.children(what.events.iter().filter_map(|e| self.event(e)))
    }

    fn event(&self, event: &Event) -> Option<El> {
        let look = self.app.look();
        match &event.payload {
            P::AssistantText { text, .. } => {
                Some(ui_markdown::reply(look, event.id.clone(), text.clone(), false).key(event.id.clone()))
            }
            P::ToolCallStarted { .. } => {
                let held = self.app.transcript(self.session)?;
                let item = Item::Event(event.clone());
                let drawn = self.app.draw(Place::Work(self.session, &held, &item))?;
                Some(col().key(event.id.clone()).child(drawn))
            }
            _ => None,
        }
    }
}

fn row_key(run: &str) -> String {
    format!("run/{run}")
}

fn chevron(open: bool) -> El {
    let turn = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    icon(&lucide::CHEVRON_RIGHT, 14.0).rotate(turn)
}

/// In a finished row's frame, so its mark sits in the checks' column.
fn load_more(look: &Look, loading: bool) -> El {
    let c = &look.c;
    let glyph = if loading {
        spinner(14.0, c.muted_foreground)
    } else {
        icon(&lucide::PLUS, 14.0)
            .color(c.muted_foreground)
            .group_color(c.foreground)
    };
    let label = if loading { "Loading…" } else { "Load more" };
    let e = row()
        .key("runs/more")
        .role("button")
        .label(label)
        .gap(8.0)
        .py(4.0)
        .pl(8.0)
        .pr(10.0)
        .items_center()
        .radius(radius::LG)
        .cursor(Cursor::Default)
        .hover_group()
        .child(row().size(20.0, 16.0).center().child(glyph))
        .child(
            text(label)
                .font(type_::UI)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        );
    let e = if loading {
        e.disabled(true)
    } else {
        e.hover_fill(fade(look.var("--sidebar-accent"), 0.5))
    };
    focus_ring(look, e).on_press(|app: &mut App| runs::more(app))
}

/// Shows a run with no tab of its own expanded in its bot's Tasks tab, which is
/// where a click on it in the chat goes. False where that is not its place.
pub fn show(app: &mut App, session: &str, run: &str, tx: &mut Tx) -> bool {
    let held = runs::of(app, session).and_then(|_| app.transcript(session));
    if held.and_then(|t| t.run(run).map(Run::has_tab)) != Some(false) {
        return false;
    }
    app.part_mut::<Runs>().selected = Some(run.into());
    app.act(Action::Panel(Some(PanelTab::Tasks)), tx);
    tx.scroll_into_view(row_key(run));
    true
}
