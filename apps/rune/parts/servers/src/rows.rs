//! What this page adds to the Settings rows: a question that takes the focus a
//! menu dropped, buttons with a button's own border inside their padding, and
//! the copy buttons of the pairing code.

use rune::{Color, El, Icon, Tx, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, focus_ring};
use ui_base::{App, type_};
use ui_settings_rows::{CancelOrConfirm, ToggleChip};

use crate::state;

/// The border React's buttons all have, which Rune draws over the padding.
const EDGE: f32 = 1.0;

/// `autoFocus`, for a control some handler has asked focus for.
pub fn auto_focus(e: El, key: String) -> El {
    e.on_mount(move |app: &mut App, tx: &mut Tx| state::take_focus(app, &key, tx))
}

/// A line of a row's detail, in its quiet small type.
pub fn line(look: &Look, words: impl Into<String>) -> El {
    text(words.into())
        .font(type_::XS)
        .color(look.c.muted_foreground)
        .wrap()
        .max_w_full()
}

/// [`line`] for what went wrong.
pub fn wrong(look: &Look, words: impl Into<String>) -> El {
    line(look, words).color(look.c.destructive)
}

/// A small button whose glyph leads: `size="sm" className="pl-2"`.
pub fn glyph_button(look: &Look, button: Button) -> El {
    button.size(Size::Sm).build(look).pl(8.0 + EDGE)
}

/// A small button of words alone.
pub fn word_button(look: &Look, button: Button) -> El {
    button.size(Size::Sm).build(look)
}

/// Remote or Share servers on a row.
pub fn toggle_chip(look: &Look, key: String, on: bool, glyph: &'static Icon, label: &str, tip: Option<String>) -> El {
    let chip = ToggleChip::new(key, glyph, label, on);
    let chip = match tip {
        Some(tip) => chip.tip(tip),
        None => chip,
    };
    chip.build(look).pl(8.0 + EDGE)
}

type Do = fn(&mut App, &str, &mut Tx);

/// A row's question. Its Cancel takes the focus asked for `{key}/cancel`.
pub struct Confirm<'a> {
    pub server: &'a str,
    pub key: String,
    pub verb: &'a str,
    pub lead: Option<&'a str>,
    pub busy: bool,
    /// Among the lines under a row, whose muted ink Cancel takes.
    pub quiet: bool,
    /// Whether it takes more lines where one is too narrow.
    pub wrap: bool,
    pub keep: Do,
    pub go: Do,
}

impl Confirm<'_> {
    pub fn build(self, look: &Look) -> El {
        let act = |f: Do| {
            let id = self.server.to_string();
            move |app: &mut App, tx: &mut Tx| f(app, &id, tx)
        };
        let cancel = format!("{}/cancel", self.key);
        let mut ask = CancelOrConfirm::new(self.key, self.verb).busy(self.busy);
        if self.quiet {
            ask = ask.muted();
        }
        if self.wrap {
            ask = ask.wrap();
        }
        if let Some(lead) = self.lead {
            ask = ask.child(line(look, lead));
        }
        auto_focus(ask.build(look, act(self.go), act(self.keep)), cancel)
    }
}

/// A copy button's glyph: a tick for a moment after.
pub fn copy_glyph(app: &App, key: &str) -> &'static Icon {
    if state::page(app).is_some_and(|p| p.copied(key)) {
        &lucide::CHECK
    } else {
        &lucide::COPY
    }
}

/// A 24px copy button, `STRIP_ICON` in React.
pub fn copy_icon(app: &App, key: String, name: &str, corner: f32) -> El {
    let look = app.look();
    let c = &look.c;
    let glyph = icon(copy_glyph(app, &key), 14.0)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let e = row()
        .key(key)
        .role("button")
        .label(name)
        .size(24.0, 24.0)
        .shrink_by(0.0)
        .center()
        .radius(corner)
        .fill(Color::TRANSPARENT)
        .hover_fill(look.var("--sidebar-accent"))
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .child(glyph);
    focus_ring(look, e)
}
