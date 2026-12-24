use rune::{Align, Color, Cursor, El, LineCap, Path, Shape, Spring, TextEdit, TextStyle, canvas, el, row, text_input};
use ui_theme::{fade, radius};

use crate::{Look, TRANSITION, focus_ring, headless};

/// What an input's box shows of the field in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldState {
    pub focused: bool,
    pub invalid: bool,
    pub disabled: bool,
    /// Drawn as `disabled` is, but still in reach. See [`busy_field`].
    pub busy: bool,
}

/// `input.tsx`'s `busy`: holds a field while what it says is sent. It is read-only,
/// since a disabled field drops focus. A web field shows no caret then.
pub fn busy_field(field: El, busy: bool) -> El {
    if !busy {
        return field;
    }
    field
        .read_only(true)
        .busy(true)
        .caret_color(Color::TRANSPARENT)
        .cursor(Cursor::NotAllowed)
}

/// `inputClassName`: the box alone, for a caller whose field is not a plain [`input`].
pub fn input_box(look: &Look, key: &str, state: FieldState, field: El) -> El {
    let c = &look.c;
    let (edge, ring) = match (state.invalid, look.dark) {
        (true, true) => (fade(c.destructive, 0.5), fade(c.destructive, 0.4)),
        (true, false) => (c.destructive, fade(c.destructive, 0.2)),
        _ if state.focused => (c.ring, fade(c.ring, 0.5)),
        _ => (c.input, fade(c.ring, 0.5)),
    };
    let fill = match (look.dark, state.disabled || state.busy) {
        (true, false) => fade(c.input, 0.3),
        (true, true) => fade(c.input, 0.8),
        (false, false) => Color::TRANSPARENT,
        (false, true) => fade(c.input, 0.5),
    };
    // The whole box is the field in React, so a press anywhere in it goes to the text.
    let mut e = headless::TextField::textbox_container(row())
        .key(key)
        .cursor(Cursor::Text)
        .h(32.0)
        // `px-2.5` and the border, which Rune draws over the padding.
        .px(11.0)
        .items_center()
        .radius(radius::LG)
        .border(1.0, edge)
        .fill(fill)
        .child(field);
    // A refused value wears its ring with or without focus.
    e = if state.invalid {
        e.outline(3.0, 0.0, ring)
    } else {
        e.focus_within_ring(3.0, 0.0, ring)
    };
    match (state.disabled, state.busy) {
        (true, _) => e.inert().opacity(0.5),
        (_, true) => e.cursor(Cursor::NotAllowed).opacity(0.5),
        _ => e,
    }
}

/// `input.tsx`: a single-line field.
///
/// Everything past `new` is a class or an attribute some caller puts on it.
pub struct Input<'a> {
    key: String,
    edit: &'a TextEdit,
    placeholder: String,
    name: Option<String>,
    height: f32,
    font: TextStyle,
    pad_left: f32,
    fill: Option<Color>,
    center: bool,
    plain: bool,
    invalid: bool,
    disabled: bool,
    busy: bool,
    read_only: bool,
    secure: bool,
}

impl<'a> Input<'a> {
    /// A field on `edit`, 32 high at 14px, with nothing wrong with it.
    pub fn new(key: impl Into<String>, edit: &'a TextEdit, placeholder: impl Into<String>) -> Input<'a> {
        Input {
            key: key.into(),
            edit,
            placeholder: placeholder.into(),
            name: None,
            height: 32.0,
            font: TextStyle {
                line_height: 20.0,
                ..TextStyle::new(14.0, 400.0)
            },
            pad_left: 10.0,
            fill: None,
            center: false,
            plain: false,
            invalid: false,
            disabled: false,
            busy: false,
            read_only: false,
            secure: false,
        }
    }

    /// What a screen reader calls it, where that is not the placeholder.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// `h-*`.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// `text-ui`, `font-mono`.
    pub fn font(mut self, font: TextStyle) -> Self {
        self.font = font;
        self
    }

    /// `pl-*`, to clear a glyph the caller lays over the field.
    pub fn pad_left(mut self, pad: f32) -> Self {
        self.pad_left = pad;
        self
    }

    /// `bg-*`. Only light mode shows it, a busy field's too: the faint fills of dark and disabled outrank a class.
    pub fn fill(mut self, fill: Color) -> Self {
        self.fill = Some(fill);
        self
    }

    /// `text-center`, for a code.
    pub fn center(mut self) -> Self {
        self.center = true;
        self
    }

    /// No box, padding or ring: a title that is typed in place.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// `aria-invalid`: red, whether or not it has focus.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Half as strong, and out of reach.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Drawn as disabled is while what it says is sent, and keeps focus.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Its text can be selected and copied, never changed.
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// `type="password"`.
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// Draws it. The text lives with the caller, so `wire` is handed the field
    /// itself to chain `.on_edit(|s| &mut s.field)` on, and `.on_submit(…)`.
    pub fn build(self, look: &Look, wire: impl FnOnce(El) -> El) -> El {
        let c = &look.c;
        let mut field = text_input(self.edit, self.font)
            .key(format!("{}/text", self.key))
            .single_line()
            .color(c.foreground)
            .placeholder(self.placeholder.clone(), c.muted_foreground)
            .label(self.name.unwrap_or(self.placeholder))
            .grow(1.0)
            .no_focus_ring()
            .invalid(self.invalid)
            .read_only(self.read_only)
            .disabled(self.disabled);
        if self.center {
            field = field.align(Align::Center);
        }
        if self.secure {
            field = field.secure();
        }
        let field = busy_field(wire(field), self.busy);
        if self.plain {
            return row().key(self.key).items_center().child(field);
        }

        let state = FieldState {
            focused: self.edit.focused,
            invalid: self.invalid,
            disabled: self.disabled,
            busy: self.busy,
        };
        let e = input_box(look, &self.key, state, field)
            .h(self.height)
            .pl(1.0 + self.pad_left);
        match self.fill {
            Some(fill) if !look.dark && !self.disabled => e.fill(fill),
            _ => e,
        }
    }
}

/// [`Input`] with nothing said about it but its placeholder.
pub fn input(look: &Look, key: &str, edit: &TextEdit, placeholder: &str, wire: impl FnOnce(El) -> El) -> El {
    Input::new(key, edit, placeholder).build(look, wire)
}

/// `switch.tsx`: 28×16, a 14px thumb travelling 12. The caller chains `.on_press(…)`.
pub fn switch(look: &Look, key: &str, name: &str, on: bool) -> El {
    let c = &look.c;
    let thumb = el()
        .absolute(1.0, 1.0)
        .size(14.0, 14.0)
        .radius(7.0)
        .fill(c.background)
        .offset(if on { 12.0 } else { 0.0 }, 0.0)
        // `transition-transform`, and it slides on a page that holds
        // its own changes still.
        .animated_changes()
        .offset_motion(TRANSITION);
    let track = el()
        .key(key)
        .role("switch")
        .label(name)
        .checked(on)
        .size(28.0, 16.0)
        .radius(8.0)
        .fill(if on { c.primary } else { fade(c.muted_foreground, 0.3) })
        .motion(Spring::new(0.15, 0.0))
        .cursor(rune::Cursor::Pointer)
        .child(thumb);
    focus_ring(look, track)
}

/// A [`switch`] that cannot be thrown now. Give it no press handler.
pub fn switch_disabled(look: &Look, key: &str, name: &str, on: bool) -> El {
    switch(look, key, name, on)
        .disabled(true)
        .cursor(rune::Cursor::NotAllowed)
        .opacity(0.5)
}

/// `spinner.tsx`: a 15% arc on a faint ring, once round in 0.4s. Drawn on a
/// 16-unit box, so its stroke is an eighth of its size.
pub fn spinner(size: f32, ink: Color) -> El {
    let arc = |share: f32, color| {
        let path = Path::arc([8.0; 2], 6.0, 0.0, std::f32::consts::TAU * share);
        canvas(
            Shape::new()
                // The box scales the path and not its stroke.
                .stroke_path(&path, size / 8.0, LineCap::Round, color)
                .view_box(16.0, 16.0),
        )
        .absolute(0.0, 0.0)
        .size(size, size)
    };
    el().size(size, size)
        .a11y_hidden()
        .child(arc(1.0, fade(ink, 0.2)))
        .child(arc(0.15, ink).looping(rune::LoopSpec::rotation(0.4).essential(true)))
}

/// What a control that fades between states fades over.
pub(crate) fn fades(e: El) -> El {
    e.hover_motion(TRANSITION, TRANSITION)
}
