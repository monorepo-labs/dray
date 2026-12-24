use rune::{Color, El, Transition, Tx, col, row, text};
use ui_icons::lucide;
use ui_theme::{radius, type_};

use crate::{ANIMATE, Button, Layer, Look, SHADOW_LG, Size, Variant, headless, popover_surface, shadows};

/// `dialog.tsx` and `alert-dialog.tsx`.
pub struct Dialog {
    key: String,
    title: String,
    title_end: Option<El>,
    heading: Option<El>,
    description: Option<String>,
    described: Option<El>,
    body: Vec<El>,
    footer: Vec<El>,
    width: f32,
    gap: f32,
    alert: bool,
    cross: bool,
    dismissible: bool,
    crossed: bool,
}

impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            key: key.into(),
            title: title.into(),
            title_end: None,
            heading: None,
            description: None,
            described: None,
            body: Vec::new(),
            footer: Vec::new(),
            width: 400.0,
            gap: 16.0,
            alert: false,
            cross: true,
            dismissible: true,
            crossed: false,
        }
    }

    /// One that needs an answer: no cross, and a press outside does nothing.
    pub fn alert(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            alert: true,
            ..Dialog::new(key, title)
        }
    }

    /// Drawn in place of the title, which goes on naming the dialog.
    pub fn heading(mut self, e: El) -> Self {
        self.heading = Some(e);
        self
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// The description where part of it is coloured or in code: `shown` is drawn
    /// and `text` is what a screen reader says.
    pub fn described(mut self, text: impl Into<String>, shown: El) -> Self {
        self.described = Some(shown);
        self.description(text)
    }

    /// A header whose right end holds a control of its own, so there is no
    /// close cross. The title's row is 28px high with or without one.
    pub fn title_end(mut self, control: Option<El>) -> Self {
        self.cross = false;
        self.title_end = Some(control.unwrap_or_else(rune::el));
        self
    }

    /// `showClose={false}`: its own buttons leave, though Escape and a press outside still do.
    pub fn no_cross(mut self) -> Self {
        self.cross = false;
        self
    }

    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }

    /// Right-aligned, in order: the destructive or confirming button goes last.
    pub fn footer(mut self, buttons: impl IntoIterator<Item = El>) -> Self {
        self.footer.extend(buttons);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Between its parts, where a caller writes `gap-*` over the 16 it has.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Neither Escape nor a press outside closes it.
    pub fn held(mut self) -> Self {
        self.dismissible = false;
        self
    }

    /// Neither Escape nor a press outside closes it, but its cross does.
    pub fn cross_only(mut self) -> Self {
        self.crossed = true;
        self.held()
    }

    pub fn build<S: 'static>(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + Clone + 'static) {
        let c = &look.c;
        let own = self.heading.is_some();
        let title = self.heading.unwrap_or_else(|| {
            text(self.title.clone())
                .font(type_::medium(type_::UI))
                .color(look.var("--popover-foreground"))
                .wrap()
        });
        let mut head = col().gap(6.0).child(match self.title_end {
            Some(end) => row()
                .min_h(28.0)
                .gap(8.0)
                .items_center()
                .child(title)
                .child(crate::grow())
                .child(end),
            None => title,
        });
        if let Some(shown) = self.described {
            head = head.child(shown);
        } else if let Some(d) = &self.description {
            head = head.child(text(d.clone()).font(type_::UI).color(c.muted_foreground).wrap());
        }
        let cross = self.cross && !self.alert && (self.dismissible || self.crossed);
        let mut card = shadows(col(), SHADOW_LG)
            .w_full()
            .max_w(self.width)
            // `p-5` and the border, which CSS counts as 1px more.
            .padding(21.0)
            .gap(self.gap)
            .radius(radius::XL)
            .border(1.0, c.border)
            .child(if cross && !own { head.pr(24.0) } else { head })
            .children(self.body);
        if !self.footer.is_empty() {
            card = card.child(row().justify_end().gap(8.0).children(self.footer));
        }
        if cross {
            let close = close.clone();
            let button = Button::new(format!("{}/close", self.key))
                .name("Close")
                .icon(&lucide::X)
                .icon_size(16.0)
                .variant(Variant::Ghost)
                .size(Size::IconXs)
                .muted()
                .build(look)
                .on_press(move |s: &mut S, tx: &mut Tx| close(s, tx));
            // The glyph's own corner sits 21px in, so its 24px button starts 4 further out.
            card = card.child(button.pin(None, Some(17.0), Some(17.0), None));
        }
        let role = if self.alert { "alertdialog" } else { "dialog" };
        headless::Dialog::new(self.key)
            .open(true)
            .role(role)
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .click_outside(self.dismissible && !self.alert)
            .close_disabled(!self.dismissible)
            // React's lifts under the pointer; Rune gives nothing outside a modal its hover.
            .scrim(
                rune::el()
                    .fill(Color::BLACK.alpha(0.5))
                    .transition(Transition::opacity().springs(ANIMATE)),
            )
            .layer_box(col().padding(16.0).center())
            .content(popover_surface(look, card).transition(Transition::scale(0.95).springs(ANIMATE)))
            .on_close_tx(close)
            .build(layer);
    }
}

/// Whether the keyboard is in a dialog, where a shortcut of the page behind has
/// no business.
pub fn in_dialog(tx: &Tx) -> bool {
    let layer = headless::dialog_layer_key("");
    tx.focused_path()
        .is_some_and(|path| path.split('/').any(|key| key.ends_with(&layer)))
}
