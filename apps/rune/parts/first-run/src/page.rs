//! What every step is laid out with: the headline, the face, the key hints and
//! the way things come in (`StepBody`, `Headline`, `Face` and `Keys` in
//! `BotSteps.tsx`, `ob-in` in `onboarding.css`).

use rune::{Color, Curve, Easing, El, Span, Spring, TextStyle, Tx, col, el, rich, row, text};
use ui_base::App;
use ui_base::faces::{Avatar, Face, Mood};

/// Tailwind's `transition-colors` and `transition-opacity`.
pub const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));
/// The same for a colour that changes in place, which Rune moves on a spring.
pub const COLOURS: Spring = Spring::new(0.15, 0.0);
/// CSS's `ease-out`.
pub const EASE_OUT: Easing = Easing::cubic(0.0, 0.0, 0.58, 1.0);

/// Seconds a thing takes to rise into place.
pub const RISE: f32 = 0.7;
/// Where the key hints lie, from the top of the page under its titlebar.
const KEYS_AT: f32 = 512.0;
const KEYS_TALL: f32 = 24.0;

/// White at `alpha`, the page's one ink.
pub fn white(alpha: f32) -> Color {
    Color::WHITE.alpha(alpha)
}

/// A line of `size` on `tall`.
pub const fn line(size: f32, tall: f32) -> TextStyle {
    TextStyle::new(size, 400.0).lh(tall)
}

/// Draws `it` as `ob-in` has it `t` seconds in: rising into place out of a blur.
pub fn rise(it: El, t: f32) -> El {
    let along = Easing::cubic(0.23, 1.0, 0.32, 1.0).eval((t / RISE).clamp(0.0, 1.0));
    let left = 1.0 - along;
    if left <= 0.0 {
        return it;
    }
    it.layer_opacity(along)
        .blur(6.0 * left)
        .offset(0.0, 12.0 * left)
        .offset_motion(rune::Anim::INSTANT)
}

/// A step's body: the headline at the same height on every page, the rest below.
pub fn body() -> El {
    col().w_full().items_center().pt(64.0)
}

/// The big line's type, which grows with the window up to 36px.
pub fn headline_type(app: &App) -> TextStyle {
    let size = (app.window.get().size.0 * 0.036).clamp(24.0, 36.0);
    TextStyle::new(size, 300.0).lh(40.0).tracking(-0.03 * size)
}

/// What the lists and the big line beside a face are as wide as. React's page
/// keeps 8px on either side for a scrollbar.
pub fn width(app: &App) -> f32 {
    (app.window.get().size.0 - 16.0 - 48.0).min(960.0)
}

/// The big line: `lead` in white, `rest` quieter after it.
pub fn headline(app: &App, lead: &str, rest: &str) -> El {
    let said = format!("{lead} {rest}");
    let quiet = Span::new(lead.len(), said.len()).color(white(0.4));
    rich(said, vec![quiet])
        .font(headline_type(app))
        .color(Color::WHITE)
        .role("heading")
        .max_w(app.window.get().size.0 - 48.0)
        .min_w(0.0)
        .truncate()
}

/// The bot's face at `size`. Each has the one clock, so a face taking over from
/// another, on a switch or a new step, carries on its breath and blink.
pub fn face(app: &App, avatar: &Avatar, size: f32, key: &str, still: bool) -> El {
    let face = Face::new("onboarding", Some(avatar))
        .key(key)
        .size(size)
        .clock(crate::flow::breath(app))
        .rare_blink();
    let face = if still {
        face.still()
    } else {
        face.mood(Mood::Alive(0.0))
    };
    face.el(app.look()).shrink_by(0.0)
}

/// One of the page's buttons: no focus of its own by Tab, as its keys are the page's.
pub fn button(key: impl Into<String>, name: &str, act: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(Into::<String>::into(key))
        .role("button")
        .label(name)
        .tab_index(-1)
        .no_focus_ring()
        .on_press(act)
}

/// A key's hint: its caps, what it does, and whether pressing the hint does it.
pub struct Hint {
    caps: &'static [&'static str],
    label: &'static str,
    bright: bool,
    act: Option<fn(&mut App, &mut Tx)>,
}

/// A hint that only says so.
pub const fn hint(caps: &'static [&'static str], label: &'static str) -> Hint {
    Hint {
        caps,
        label,
        bright: false,
        act: None,
    }
}

impl Hint {
    /// Does `act` when it is pressed too.
    pub const fn does(self, act: fn(&mut App, &mut Tx)) -> Hint {
        Hint { act: Some(act), ..self }
    }

    /// Stands out: the way past a step.
    pub const fn bright(self) -> Hint {
        Hint { bright: true, ..self }
    }

    fn draw(self) -> El {
        let (ink, ring) = if self.bright { (0.8, 77.0) } else { (0.6, 38.0) };
        let caps = self.caps.iter().map(|cap| {
            row()
                .h(KEYS_TALL)
                .min_w(KEYS_TALL)
                .px(6.0)
                .center()
                .radius(6.0)
                .border(1.0, white(ring / 255.0))
                .child(text(*cap).font(line(12.0, 16.0)).color(white(ink)))
        });
        let said = text(self.label)
            .font(line(13.0, 18.0))
            .color(white(if self.bright { 0.8 } else { 0.4 }))
            .nowrap();
        let key = format!("hint/{}", self.label);
        let hint = match self.act {
            Some(act) => button(key, self.label, act),
            None => row().key(key).inert(),
        };
        hint.items_center().gap(8.0).shrink_by(0.0).children(caps).child(said)
    }
}

/// The key hints under a step, at one height on every page.
pub fn hints(hints: impl IntoIterator<Item = Hint>) -> El {
    row()
        .key("hints")
        .absolute(0.0, KEYS_AT)
        .w_full()
        .h(KEYS_TALL)
        .justify_center()
        .gap(24.0)
        .children(hints.into_iter().map(Hint::draw))
}

/// A step under the titlebar: its body, its hints, and whatever lies `over`
/// them, scrolling where the window is too short for it.
pub fn step(body: El, keys: El, over: Option<El>) -> El {
    let foot = if over.is_some() {
        KEYS_AT + 52.0
    } else {
        KEYS_AT + KEYS_TALL
    };
    el().w_full().min_h(foot).child(body).child(keys).children(over)
}

/// What went wrong, under what it went wrong with.
pub fn failure(error: &str) -> El {
    text(error.to_string())
        .font(line(13.0, 18.0))
        .color(Color::srgb(0xe84447))
        .mt(16.0)
        .wrap()
}
