//! `MissingCli` in `PrPanel.tsx`: `gh` or `glab` is not here, or not logged in.
//! The words to paste, a way to copy them, and a way to look again.

use rune::{Align, ColorSpan, Cursor, El, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, focus_ring};
use ui_base::{Action, App, json, radius, type_};
use ui_open_with::{TERMINAL_OPENER, open_in_button};

use crate::prs::{GH_LINUX_PAGE, Unavailable, cli_fix_command};
use crate::{reads, state};

#[derive(Default)]
pub struct State {
    checking: bool,
    /// The last look found nothing new.
    still: bool,
    /// Counts copies, so an older one's tick can't clear a newer one's.
    copies: u64,
    copied: bool,
}

fn held(app: &mut App) -> &mut State {
    &mut app.part_mut::<crate::State>().missing
}

fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "mac",
        other => other,
    }
}

/// The whole page, in place of the list no row can be drawn for.
pub fn missing(app: &App, error: &Unavailable, cwd: &str, loading: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let own = &state(app).missing;
    let note = |words: &str| {
        text(words)
            .font(type_::UI)
            .color(c.muted_foreground)
            .align(Align::Center)
            .wrap()
            .max_w(256.0)
    };
    let lead = if error.gitlab() {
        "Merge requests come from the GitLab CLI."
    } else {
        "Pull requests come from the GitHub CLI."
    };
    let command = cli_fix_command(error, os());
    let guide = command.is_none().then(|| {
        small("pulls/guide", "Guide")
            .icon(&lucide::EXTERNAL_LINK)
            .build(look)
            .h(24.0)
            .on_press(|app: &mut App, tx: &mut rune::Tx| app.act(Action::OpenUrl(GH_LINUX_PAGE.into()), tx))
    });
    let terminal = open_in_button(app, "pulls/missing", cwd, &TERMINAL_OPENER, None);
    let busy = own.checking || loading;
    let kind = error.clone();
    let look_again = small("pulls/recheck", if busy { "Looking…" } else { "Recheck" })
        .disabled(busy)
        .build(look)
        .h(24.0);
    let look_again = if busy {
        look_again
    } else {
        look_again.on_press(move |app: &mut App| recheck(app, &kind))
    };
    let still = own.still.then(|| {
        let cli = if error.gitlab() { "glab" } else { "gh" };
        let start = "Still no ".len() as u32;
        let words = format!("Still no {cli} — Dray looks where your login shell looks.");
        let lit = ColorSpan::new(start, start + cli.len() as u32, c.foreground);
        note(&words).spans(vec![lit.to_span()])
    });
    col()
        .on_unmount(|app: &mut App, _| *held(app) = State::default())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(12.0)
        .padding(24.0)
        .child(note(lead))
        .children(command.map(|command| chip(app, command)))
        .child(
            row()
                .gap(6.0)
                .items_center()
                .children(guide)
                .children(terminal)
                .child(look_again),
        )
        .children(still)
}

fn small(key: &str, label: &str) -> Button {
    Button::new(key).label(label).variant(Variant::Ghost).size(Size::Sm)
}

fn chip(app: &App, command: String) -> El {
    let look = app.look();
    let c = &look.c;
    let copied = state(app).missing.copied;
    let glyph = if copied { &lucide::CHECK } else { &lucide::COPY };
    let button = row()
        .key("pulls/copy")
        .role("button")
        .label(format!("Copy {command}"))
        .size(24.0, 24.0)
        .center()
        .radius(radius::SM)
        .cursor(Cursor::Pointer)
        .hover_fill(look.var("--sidebar-accent"))
        .hover_group()
        .child(icon(glyph, 14.0).color(c.muted_foreground).group_color(c.foreground));
    let words = command.clone();
    row()
        .gap(4.0)
        .py(4.0)
        .pr(4.0)
        .pl(8.0)
        .items_center()
        .radius(radius::MD)
        .border(1.0, if look.dark { c.input } else { c.border })
        .border_layout()
        .child(text(command).font(type_::CODE).color(c.foreground))
        .child(
            focus_ring(look, button).on_press(move |app: &mut App, tx: &mut rune::Tx| {
                tx.copy(words.clone());
                let own = held(app);
                own.copied = true;
                own.copies += 1;
                let copy = own.copies;
                reads::later(app, 1600, move |app, _| {
                    let own = held(app);
                    own.copied &= own.copies != copy;
                });
            }),
        )
}

/// Logging in moves no binary, so only a missing one is looked for again.
fn recheck(app: &mut App, error: &Unavailable) {
    let cmd = match error {
        // This one also forgets glab's host list, read before the login.
        Unavailable::GlabNotAuthenticated(_) => {
            return app.call("recheck_gh", json!({}), |app, _, _| reads::refresh(app));
        }
        Unavailable::NoCli => "recheck_gh",
        Unavailable::NoGlab => "recheck_glab",
        _ => return reads::refresh(app),
    };
    let own = held(app);
    own.checking = true;
    own.still = false;
    app.call(cmd, json!({}), |app, reply, _| {
        let found = reply.is_ok_and(|v| v == true);
        let own = held(app);
        own.checking = false;
        own.still = !found;
        if found {
            reads::refresh(app);
        }
    });
}
