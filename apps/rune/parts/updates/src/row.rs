//! The update notice at the sidebar's foot (`UpdateRow.tsx`). Drawn only while
//! there is something to say.

use rune::{Cursor, El, Icon, LoopSpec, Side, TextStyle, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, ManualCheck, UpdateStatus, type_};
use ui_updates::server_update;
use ui_updates::updater;

const BLOCKED: &str = "Waiting for the turn running on this machine to finish.";

/// The row, or in the icon rail each line's icon with its words in a tooltip.
pub fn view(app: &App, icon_only: bool) -> Option<El> {
    let state = updater::state(app);
    let note = |glyph, words: &str| note(app, glyph, words, icon_only);
    let lines = match &state.status {
        None => {
            let line = match state.manual {
                ManualCheck::Checking => note(Glyph::Turning(&lucide::ROTATE_CW), "Checking for updates…"),
                ManualCheck::UpToDate => note(Glyph::Still(&lucide::CHECK), "Up to date"),
                ManualCheck::Failed => note(Glyph::Still(&lucide::TRIANGLE_ALERT), "Couldn't check for updates"),
                // The offer a failed install was for can go while the failure stays.
                ManualCheck::InstallFailed | ManualCheck::RelaunchFailed => {
                    note(Glyph::Still(&lucide::TRIANGLE_ALERT), state.manual.failure()?)
                }
                ManualCheck::Idle => return None,
            };
            vec![line]
        }
        Some(UpdateStatus::Downloading { version, percent }) => {
            let words = format!("Downloading v{version}");
            let glyph = Glyph::Still(&lucide::DOWNLOAD);
            vec![if icon_only {
                let percent = percent.map(|p| format!(" · {p}%")).unwrap_or_default();
                note(glyph, &format!("{words}{percent}"))
            } else {
                let words = muted(app, &words, type_::UI).truncate().min_w(0.0).shrink();
                let percent = percent.map(|p| muted(app, &format!("{p}%"), type_::UI));
                line(app, glyph, words).children(percent.map(|p| row().grow(1.0).justify_end().child(p)))
            }]
        }
        Some(UpdateStatus::Ready { version, .. }) => {
            // Over the button, not instead of it: the downloaded update is still
            // held, so pressing again is the cure for one failure and harmless
            // for the other.
            let failure = state
                .manual
                .failure()
                .map(|f| note(Glyph::Still(&lucide::TRIANGLE_ALERT), f));
            let button = restart(app, version, icon_only);
            failure.into_iter().chain([button]).collect()
        }
    };
    Some(footer(lines))
}

fn footer(lines: Vec<El>) -> El {
    col().key("update-row").w_full().padding(8.0).children(lines)
}

enum Glyph {
    Still(&'static Icon),
    Turning(&'static Icon),
}

impl Glyph {
    fn draw(self, app: &App) -> El {
        let ink = app.look().c.muted_foreground;
        match self {
            Glyph::Still(i) => icon(i, 16.0).color(ink),
            Glyph::Turning(i) => icon(i, 16.0).color(ink).looping(LoopSpec::rotation(1.0)),
        }
    }
}

fn muted(app: &App, words: &str, style: TextStyle) -> El {
    text(words)
        .font(style.features("'tnum' 1"))
        .color(app.look().c.muted_foreground)
}

/// A line the row states rather than offers.
fn note(app: &App, glyph: Glyph, words: &str, icon_only: bool) -> El {
    if icon_only {
        return row()
            .role("img")
            .label(words)
            .w_full()
            .justify_center()
            .py(6.0)
            .child(glyph.draw(app))
            .help(words)
            .help_side(Side::Right);
    }
    line(app, glyph, muted(app, words, type_::UI).wrap().min_w(0.0).shrink())
}

fn line(app: &App, glyph: Glyph, words: El) -> El {
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(6.0)
        .py(4.0)
        .child(glyph.draw(app))
        .child(words)
}

fn restart(app: &App, version: &str, icon_only: bool) -> El {
    let look = app.look();
    let blocked = updater::blocked(app);
    let full = format!("Restart to update to v{version}");
    let mut button = Button::new("update-row/restart")
        .icon(&lucide::ROTATE_CW)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .font(type_::medium(type_::UI));
    if icon_only {
        button = button.name(full.clone());
    } else {
        button = button
            .label("Restart to update")
            .trailing(row().grow(1.0).justify_end().child(muted(
                app,
                &format!("v{version}"),
                type_::medium(type_::UI),
            )));
    }
    let mut e = button.build(look).w_full();
    e = if icon_only {
        e.px(1.0)
    } else {
        e.justify_start().px(7.0)
    };
    if blocked || icon_only {
        e = e
            .help(if blocked { BLOCKED.into() } else { full })
            .help_side(if icon_only { Side::Right } else { Side::Top });
    }
    if blocked {
        // Not `disabled`: that would take the tooltip that says why, and the tab stop.
        e = e.aria_disabled(true).layer_opacity(0.5).cursor(Cursor::Default);
    }
    e.on_press(|app: &mut App| {
        if !updater::blocked(app) {
            server_update::request_install(app);
        }
    })
}
