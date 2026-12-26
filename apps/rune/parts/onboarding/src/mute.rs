//! The song's control, at the titlebar row's right end (`MuteButton.tsx`): mute
//! and unmute while it plays, play again once it is over.

use rune::{Color, Cursor, Curve, Easing, El, Icon, el, icon, row};
use ui_base::App;
use ui_base::shell::TITLEBAR;

use crate::music::{self, Music};

/// `duration-200 ease-out`.
const EASE: Curve = Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0));

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    On,
    Muted,
    Again,
}

impl Shown {
    const ALL: [Shown; 3] = [Shown::On, Shown::Muted, Shown::Again];

    fn of(music: &Music) -> Option<Shown> {
        music.played.then_some(match music {
            Music { playing: false, .. } => Shown::Again,
            Music { muted: true, .. } => Shown::Muted,
            _ => Shown::On,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Shown::On => "Mute music",
            Shown::Muted => "Unmute music",
            Shown::Again => "Play music again",
        }
    }

    fn glyph(self) -> &'static Icon {
        match self {
            Shown::On => &ON,
            Shown::Muted => &MUTED,
            Shown::Again => &AGAIN,
        }
    }
}

/// The button, absent until the song has played this run. Faint until pointed
/// at, so it never competes with the page.
pub fn button(app: &App) -> Option<El> {
    let music = app.part::<Music>()?;
    let shown = Shown::of(music)?;
    // Stacked and cross-faded, so a swap eases rather than cuts.
    let glyphs = Shown::ALL.map(|one| {
        let on = one == shown;
        icon(one.glyph(), 20.0)
            .key(one.label())
            .color(Color::WHITE)
            .absolute(0.0, 0.0)
            .a11y_hidden()
            .animated_changes()
            .opacity(if on { 1.0 } else { 0.0 })
            .opacity_motion(EASE)
            .scale(if on { 1.0 } else { 0.75 })
            .scale_motion(EASE)
    });
    let face = el().size(20.0, 20.0).children(glyphs);
    let button = row()
        .key("onboarding/mute")
        .role("button")
        .label(shown.label())
        .h(TITLEBAR)
        .px(16.0)
        .shrink_by(0.0)
        .center()
        .cursor(Cursor::Default)
        .hover_group()
        .hover_motion(EASE, EASE)
        .no_focus_ring()
        .on_press(music::pressed)
        .child(face.group_opacity(0.2, 1.0));
    // `aria-pressed`, which says nothing once there is only the one thing to do.
    Some(if music.playing {
        button.checked(music.muted)
    } else {
        button
    })
}

/// A bare 24-grid stroke of 2 with square caps and sharp joins, as the sign-in
/// cards' icons are drawn.
macro_rules! glyph {
    ($id:literal, $($d:literal),+) => {
        Icon::svg($id, concat!(
            r#"<svg viewBox="0 0 24 24"><path d=""#, $($d),+,
            r#"" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"/></svg>"#,
        ))
    };
}

static ON: Icon = glyph!(
    "onboarding-music-on",
    "M3 9h4l5-4v14l-5-4H3Z",
    "M16 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14"
);
static MUTED: Icon = glyph!("onboarding-music-muted", "M3 9h4l5-4v14l-5-4H3Z", "M16 9l6 6M22 9l-6 6");
static AGAIN: Icon = glyph!(
    "onboarding-music-again",
    "M4 12a8 8 0 1 0 8-8 8.7 8.7 0 0 0-6 2.45L4 8.5M4 4v4.5h4.5"
);
