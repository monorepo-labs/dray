//! The page a stopped dev server leaves, in place of Chromium's: whose it was,
//! where it ran and since when, a way to ask for it back, and what still runs.
//! And the one a crash leaves, in place of the page's last picture.

use rune::{El, Icon, TextStyle, col, icon, row, text};
use ui_base::faces::Face;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, spinner};
use ui_base::theme::Theme;
use ui_base::{App, type_};

use crate::calls::{self, Owner, web};
use crate::chrome::tool_wash;
use crate::start::{groups, unseen, watch};
use crate::web::{Ask, Pane, Stopped, Tab, Web};

/// How long ago a server stopped, in the page's own sentence.
fn ago(ms: i64) -> String {
    let mins = ms / 60_000;
    if mins < 1 {
        return "stopped just now".into();
    }
    if mins < 60 {
        return format!("stopped {mins} min ago");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("stopped {hours} hr ago");
    }
    let days = hours / 24;
    format!("stopped {days} day{} ago", if days == 1 { "" } else { "s" })
}

pub fn stopped(app: &App, w: &Web, pane: &Pane, tab: &Tab, gone: &Stopped) -> El {
    let look = app.look();
    let c = &look.c;
    let (browser, port, id) = (&pane.session, gone.port, tab.id);
    let mut owners = calls::owners(app, browser);
    let own = gone.session.as_ref().is_some_and(|s| s == browser);
    let task = gone
        .session
        .as_ref()
        .filter(|_| !own)
        .filter(|s| calls::tasks_of(app, browser).contains(s))
        .and_then(|s| app.store.session(s));
    if let Some(session) = gone
        .session
        .as_ref()
        .filter(|s| owners.iter().all(|o| o.session != **s))
    {
        owners.push(Owner {
            session: session.clone(),
            task: false,
        });
    }
    let asked = task.or_else(|| app.store.session(browser).filter(|_| own));
    let machine = gone.session.as_ref().and_then(|s| calls::machine_of(app, s));
    let here = if cfg!(target_os = "macos") {
        "This Mac"
    } else {
        "This machine"
    };
    let machine = machine.map_or(here.into(), |id| app.machines.servers.name(&id));

    let muted = c.muted_foreground;
    let ui = |words: String, ink| text(words).font(type_::UI).color(ink);
    let fact = |glyph, words: String| {
        let mark = icon(glyph, 14.0).color(muted);
        row().gap(4.0).items_center().child(mark).child(ui(words, muted))
    };
    let facts = row()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gaps(4.0, 12.0)
        .children(task.map(|t| {
            row()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(Face::new(t.session_id.as_str(), None).size(14.0).el(look))
                .child(ui(t.title.clone(), c.foreground).truncate().min_w(0.0).shrink())
        }))
        .child(fact(&lucide::SERVER, machine))
        .child(fact(&lucide::CLOCK, ago(calls::now(app) - gone.since)));

    let state = w.asked.get(&(browser.clone(), id));
    let ask = asked.map(|item| {
        let (sending, sent) = (state == Some(&Ask::Sending), state == Some(&Ask::Sent));
        let label = match (sent, task.is_some()) {
            (true, _) => "Asked",
            (_, true) => "Ask the task to restart it",
            _ => "Ask the agent to restart it",
        };
        let (of, who) = (browser.clone(), item.session_id.clone());
        button(look, "ask", label, Variant::Default, sending, sending || sent)
            .on_press(move |app: &mut App| calls::ask_restart(app, &of, id, &who, port))
    });
    let here = format!("stopped/{id}/{}", pane.key());
    let (again, page) = (pane.clone(), here.clone());
    let retry = button(look, "retry", "Retry", Variant::Outline, gone.retrying, gone.retrying)
        .hover_fill(tool_wash(look))
        .on_press(move |app: &mut App| {
            calls::reread(app, &page);
            calls::navigate(app, &again, "reload");
        });
    let error = match state {
        Some(Ask::Failed(why)) => Some(ui(why.clone(), c.destructive).wrap().align(rune::Align::Center)),
        _ => None,
    };
    let title = format!("Nothing is answering on localhost:{port}");
    let answer = answer(look, &lucide::UNPLUG, title)
        .child(facts)
        .child(row().pt(4.0).gap(8.0).children(ask).child(retry))
        .children(error);

    let running = groups(app, &here, browser, &owners);
    let list = (!running.is_empty()).then(|| {
        // The list sits apart from the buttons, a page of its own below the answer.
        col().mt(44.0).w_full().max_w(384.0).gap(16.0).children(running)
    });
    let left = (browser.clone(), id);
    // What was asked is this visit's: another tab's, or this one's again, starts over.
    let visit = unseen("visit").on_unmount(move |app: &mut App, _| {
        web(app).asked.remove(&left);
    });
    let column = col()
        .w_full()
        .items_center()
        .gap(20.0)
        .child(answer)
        .children(list)
        .child(watch(app, pane, &owners, &here))
        .child(visit);
    crate::start::page(format!("stopped/{browser}/{id}"), column).fill(c.card)
}

pub const CRASHED: &str = "This page crashed";

/// A crashed page's place, until the tab has another document.
pub fn crashed(app: &App, pane: &Pane, tab: &Tab) -> El {
    let look = app.look();
    let again = pane.clone();
    let reload = button(look, "reload", "Reload", Variant::Outline, tab.loading, tab.loading)
        .hover_fill(tool_wash(look))
        .on_press(move |app: &mut App| calls::navigate(app, &again, "reload"));
    let answer = answer(look, &lucide::TRIANGLE_ALERT, CRASHED.into()).child(row().pt(4.0).child(reload));
    crate::start::page(format!("crashed/{}/{}", pane.session, tab.id), answer).fill(look.c.card)
}

/// What happened to the page, under its mark.
fn answer(look: &Theme, glyph: &'static Icon, title: String) -> El {
    let font = TextStyle {
        line_height: 24.0,
        ..TextStyle::new(16.0, 500.0)
    };
    let title = text(title).font(font).color(look.c.foreground);
    col()
        .items_center()
        .gap(8.0)
        .max_w_full()
        .child(icon(glyph, 24.0).color(look.c.muted_foreground))
        .child(title.wrap().align(rune::Align::Center))
}

fn button(look: &Theme, key: &str, label: &str, variant: Variant, busy: bool, off: bool) -> El {
    let ink = match variant {
        Variant::Default => look.c.button_primary_foreground,
        _ => look.c.foreground,
    };
    let mut button = Button::new(format!("stopped/{key}"))
        .label(label)
        .variant(variant)
        .size(Size::Sm)
        .disabled(off);
    if busy {
        button = button.leading(spinner(14.0, ink));
    }
    button.build(look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_ago_a_server_stopped() {
        const MIN: i64 = 60_000;
        for (ms, want) in [
            (0, "stopped just now"),
            (MIN - 1, "stopped just now"),
            (3 * MIN, "stopped 3 min ago"),
            (60 * MIN, "stopped 1 hr ago"),
            (24 * 60 * MIN, "stopped 1 day ago"),
            (49 * 60 * MIN, "stopped 2 days ago"),
        ] {
            assert_eq!(ago(ms), want);
        }
    }
}
