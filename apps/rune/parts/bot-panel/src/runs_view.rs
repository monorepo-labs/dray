//! "Subagents" and "Background tasks" under a bot's task list. A run's own row
//! is the `runs` part's, at [`Place::RunRow`].

use rune::{Cursor, El, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring, fold_heading, section_heading, spinner};
use ui_base::turns::Run;
use ui_base::{App, Place, fade, radius, type_};

use crate::runs::{self, Runs, Sections};

pub fn section(app: &App, session: &str) -> Option<El> {
    let state = runs::of(app, session)?;
    let Sections {
        running,
        finished,
        shells,
        more,
    } = runs::sections(app, session);
    let look = app.look();
    let row = |run: &Run, at: Option<&str>| app.draw(Place::RunRow(session, run, at));
    let mut out = col().key("runs").w_full();
    if !running.is_empty() || !finished.is_empty() {
        // With finished runs the count is those, folded under the chevron, and
        // a total is never known while pages remain.
        let heading = match finished.len() {
            0 => section_heading(
                look,
                "Subagents",
                (running.len() > 1).then(|| running.len().to_string()),
            ),
            n => {
                let count = if more { format!("{n}+") } else { n.to_string() };
                let toggle = |app: &mut App| {
                    let state = app.part_mut::<Runs>();
                    state.open = !state.open;
                };
                fold_heading(
                    look,
                    "Subagents",
                    Some(count),
                    "completed subagents",
                    state.open,
                    toggle,
                )
            }
        };
        out = out.child(heading.children(stop_all(app, session, "agents", &running)));
        if !running.is_empty() || state.open {
            let mut list = list().children(running.iter().filter_map(|r| row(r, None)));
            if state.open {
                list = list.children(finished.iter().filter_map(|r| row(r, r.last_at.as_deref())));
                if more {
                    list = list.child(load_more(look, state.loading));
                }
            }
            out = out.child(list);
        }
    }
    if !shells.is_empty() {
        let n = shells.iter().filter(|r| !r.done).count();
        let heading = section_heading(look, "Background tasks", (n > 1).then(|| n.to_string()));
        out = out
            .child(heading.children(stop_all(app, session, "shells", &shells)))
            .child(list().children(shells.iter().filter_map(|r| row(r, None))));
    }
    Some(out)
}

fn list() -> El {
    col().w_full().gap(2.0).px(4.0).pb(8.0)
}

/// Over two rows or more that have a Stop of their own. Only a run the harness
/// still holds can be stopped: a dead child's tasks died with it.
fn stop_all(app: &App, session: &str, of: &str, over: &[Run]) -> Option<El> {
    let running = over.iter().filter(|r| !r.done && runs::live(app, session));
    let tasks: Vec<String> = running.filter_map(|r| r.task_id.clone()).collect();
    if tasks.len() < 2 {
        return None;
    }
    let session = session.to_string();
    let button = Button::new(format!("runs/stop-all/{of}"))
        .label("Stop all")
        .font(type_::medium(type_::UI))
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .muted()
        .build(app.look())
        .on_press(move |app: &mut App| {
            for task in &tasks {
                runs::stop(app, &session, task);
            }
        });
    // Pulled out by its own padding, so the words end on the rows' edge.
    Some(row().grow(1.0).justify_end().child(button.my(-4.0).mr(-8.0)))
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
