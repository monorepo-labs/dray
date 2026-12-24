//! The locks, lines and fields this tab is drawn from.

use rune::{Color, El, Icon, SecretInput, Side, TextEdit, TextStyle, Tx, icon, row, text};
use ui_base::kit::{At, FieldState, Look, input_box, menu_trigger};
use ui_base::{App, type_};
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

/// The line under a title.
pub fn detail(words: impl Into<String>, ink: Color) -> El {
    text(words.into()).font(type_::XS).color(ink).wrap()
}

/// What went wrong, in red, broken anywhere so a long path stays in its card.
pub fn problem(look: &Look, words: &str) -> El {
    text(words).font(type_::UI).color(look.c.destructive).wrap_anywhere()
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

/// Makes `e` the button that opens menu `id`. The menu goes with its button, as
/// Radix's does.
pub fn opens_menu(e: El, id: &str, trigger: String) -> El {
    let (id, gone) = (id.to_string(), id.to_string());
    menu_trigger(e, move |app: &mut App, _: &mut Tx| {
        app.open_menu(id.clone(), At::Key(trigger.clone(), Side::Bottom));
    })
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        app.menu.take_if(|m| m.id == gone);
    })
}
