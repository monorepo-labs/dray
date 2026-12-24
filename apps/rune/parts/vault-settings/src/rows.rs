//! The card, rows and fields this tab is drawn from.
//!
//! `SettingsCard.tsx` belongs to `settings-rows`; its rows stand in here until it lands.

use rune::{
    Color, El, HasPopup, Icon, Key, KeyEvent, SecretInput, Side, TextEdit, TextStyle, Tx, col, el, icon, row, text,
};
use ui_base::kit::{At, FieldState, Look, focus_ring, input_box};
use ui_base::{App, fade, radius, type_};
use ui_vault::passphrase_input;

/// The frames' lock: a solid body, the shackle lifted off its right post when open.
pub static LOCK: Icon = Icon::svg(
    "vault-lock",
    r##"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M7 10V7a5 5 0 0 1 10 0v3" fill="none" stroke="currentColor" stroke-width="2.4"/><rect x="4" y="10" width="16" height="12" rx="3"/></svg>"##,
);
pub static LOCK_OPEN: Icon = Icon::svg(
    "vault-lock-open",
    r##"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M7 10V7a5 5 0 0 1 9.7-1.7" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><rect x="4" y="10" width="16" height="12" rx="3"/></svg>"##,
);
/// No passphrase yet: the shackle over a dashed body, a lock not made yet.
pub static LOCK_DASHED: Icon = Icon::svg(
    "vault-lock-dashed",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M7 10V7a5 5 0 0 1 10 0v3" stroke-width="2.4"/><rect x="5" y="11" width="14" height="10" rx="2.5" stroke-width="2" stroke-dasharray="3 2.5"/></svg>"##,
);

/// `text-sm`, which inputs and full-size buttons are set in.
pub const SM: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// The filled card, its rows split by the page's own tone.
pub fn card(look: &Look, key: &str, rows: impl IntoIterator<Item = El>) -> El {
    let line = look.var_or("--settings-card-divide", look.c.background);
    let mut card = col()
        .key(key)
        .w_full()
        .radius(radius::XL)
        .fill(look.var_or("--settings-card", look.c.card));
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().h(1.0).w_full().fill(line));
        }
        card = card.child(row);
    }
    card
}

/// One row of a card: a tile, a title with a line under it, and what it does at its end.
#[derive(Default)]
pub struct CardRow {
    pub icon: Option<El>,
    pub title: String,
    pub detail: Option<El>,
    /// The title steps back.
    pub dim: bool,
    pub controls: Vec<El>,
    /// Under the row, indented to the title.
    pub below: Vec<El>,
    pub pad_left: f32,
    pub pad_bottom: f32,
}

impl CardRow {
    pub fn new(title: impl Into<String>) -> CardRow {
        CardRow {
            title: title.into(),
            pad_left: 8.0,
            pad_bottom: 8.0,
            ..CardRow::default()
        }
    }

    pub fn build(self, look: &Look, key: &str) -> El {
        let c = &look.c;
        let indent = if self.icon.is_some() { 44.0 } else { 4.0 };
        let ink = if self.dim { c.muted_foreground } else { c.foreground };
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .pl(if self.icon.is_some() { 0.0 } else { 4.0 })
            .child(text(self.title).font(type_::medium(type_::UI)).color(ink).truncate())
            .children(self.detail);
        let mut line = row()
            .w_full()
            .min_h(32.0)
            .items_center()
            .gap(12.0)
            .children(self.icon)
            .child(words);
        if !self.controls.is_empty() {
            line = line.child(row().items_center().gap(12.0).children(self.controls));
        }
        let mut e = col()
            .key(key)
            .w_full()
            .gap(8.0)
            .pt(8.0)
            .pr(8.0)
            .pl(self.pad_left)
            .pb(self.pad_bottom)
            .child(line);
        if !self.below.is_empty() {
            e = e.child(col().w_full().gap(8.0).pl(indent).children(self.below));
        }
        e
    }
}

/// A row's icon on its tile.
pub fn icon_tile(look: &Look, i: &'static Icon) -> El {
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(look.c.veil_raised)
        .child(icon(i, 16.0).color(look.c.foreground))
}

/// The line under a title.
pub fn detail(words: impl Into<String>, ink: Color) -> El {
    text(words.into()).font(type_::XS).color(ink).wrap()
}

/// What went wrong, in red, broken anywhere so a long path stays in its card.
pub fn problem(look: &Look, words: &str) -> El {
    text(words).font(type_::UI).color(look.c.destructive).wrap_anywhere()
}

/// `SettingsCard.tsx`'s IconToggle at `icon-sm`: green while on, an outline while off.
pub fn icon_toggle(look: &Look, key: String, i: &'static Icon, tip: &str, on: bool) -> El {
    let c = &look.c;
    let (fill, hover, ink) = if on {
        (fade(c.accent_add, 0.15), fade(c.accent_add, 0.25), c.accent_add)
    } else if look.dark {
        (fade(c.input, 0.3), fade(c.input, 0.5), c.muted_foreground)
    } else {
        (c.card, look.fill_soft(), c.muted_foreground)
    };
    let e = row()
        .key(key)
        .role("button")
        .label(tip)
        .checked(on)
        .size(28.0, 28.0)
        .center()
        .radius(radius::LG)
        .fill(fill)
        .hover_fill(hover)
        .cursor(rune::Cursor::Pointer)
        .press_offset(0.0, 1.0)
        .help(tip)
        .child(icon(i, 16.0).color(ink));
    let e = if on {
        e
    } else {
        e.border(1.0, if look.dark { c.input } else { c.border })
    };
    focus_ring(look, e).press_on_return()
}

/// The dialog's Name. `wire` binds it. `fixed` is `readOnly`, on the one being replaced.
pub fn name_field(look: &Look, edit: &TextEdit, mut state: FieldState, fixed: bool, wire: impl FnOnce(El) -> El) -> El {
    let c = &look.c;
    state.focused = edit.focused;
    // CSS counts a disabled input as `read-only` too.
    let quiet = fixed || state.disabled;
    let input = rune::text_input(edit, SM)
        .key("secret/name/text")
        .single_line()
        .autocorrect(false)
        .spellcheck(false)
        .read_only(fixed)
        .color(if quiet { c.muted_foreground } else { c.foreground })
        .placeholder("GITHUB_TOKEN", c.muted_foreground)
        .label("Name")
        .invalid(state.invalid)
        .disabled(state.disabled)
        .grow(1.0)
        .no_focus_ring();
    let e = input_box(look, "secret/name", state, wire(input)).grow(1.0).min_w(0.0);
    if fixed && !look.dark && !state.disabled {
        e.fill(c.muted)
    } else {
        e
    }
}

/// [`passphrase_input`] under a label of its own. `lock` draws the lock inside
/// it, as each passphrase row's first field has.
#[allow(clippy::too_many_arguments)]
pub fn secret_field(
    look: &Look,
    key: &str,
    edit: &SecretInput,
    label: &str,
    placeholder: &str,
    lock: bool,
    state: FieldState,
    wire: impl FnOnce(El) -> El,
) -> El {
    let e = passphrase_input(look, key, edit, placeholder, state, |e| wire(e.label(label))).grow(1.0);
    if !lock {
        return e;
    }
    // The glyph stands 10 in, over a field whose words start at 33. It sits
    // outside the field in React, so its box shares the row's room without the
    // padding counting for it.
    let glyph = icon(&LOCK, 14.0).color(look.c.muted_foreground);
    row()
        .grow(1.0)
        .min_w(0.0)
        .child(e.pl(33.0))
        .child(glyph.pin(Some(10.0), Some(9.0), None, None))
}

/// Makes `e` the button that opens menu `id`, by a press, Return or Down. The
/// keyboard lands on the menu's row `first`, the pointer on none. The menu goes
/// with its button, as Radix's does.
pub fn opens_menu(e: El, id: &str, trigger: String, first: usize) -> El {
    let gone = id.to_string();
    let row = format!("{id}/{first}");
    let (id, on_down) = (id.to_string(), (id.to_string(), trigger.clone(), row.clone()));
    let open = |app: &mut App, id: &str, trigger: &str| {
        app.open_menu(id, At::Key(trigger.into(), Side::Bottom));
    };
    e.has_popup(HasPopup::Menu)
        .press_on_return()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            open(app, &id, &trigger);
            if tx.focus_visible() {
                tx.focus_when_shown(row.clone(), true);
            }
        })
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let (id, trigger, row) = &on_down;
            let opens = key.key == Key::Down;
            if opens {
                open(app, id, trigger);
                tx.focus_when_shown(row.clone(), true);
            }
            opens
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            app.menu.take_if(|m| m.id == gone);
        })
}
