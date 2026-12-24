use rune::{Color, El, Transition, Tx, col, row, text};
use ui_icons::lucide;
use ui_theme::{radius, type_};

use crate::{Button, Layer, Look, Size, Variant, headless, popover_surface, shadows};

/// `dialog.tsx` and `alert-dialog.tsx`.
pub struct Dialog {
    key: String,
    title: String,
    head: Option<El>,
    description: Option<String>,
    body: Vec<El>,
    footer: Vec<El>,
    width: f32,
    alert: bool,
    dismissible: bool,
    cross: bool,
}

impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            key: key.into(),
            title: title.into(),
            head: None,
            description: None,
            body: Vec::new(),
            footer: Vec::new(),
            width: 400.0,
            alert: false,
            dismissible: true,
            cross: true,
        }
    }

    /// One that needs an answer: no cross, and a press outside does nothing.
    pub fn alert(key: impl Into<String>, title: impl Into<String>) -> Dialog {
        Dialog {
            alert: true,
            ..Dialog::new(key, title)
        }
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Drawn in place of the title's own line, which a screen reader still says.
    pub fn head(mut self, head: El) -> Self {
        self.head = Some(head);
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

    /// Neither Escape nor a press outside closes it.
    pub fn held(mut self) -> Self {
        self.dismissible = false;
        self.cross = false;
        self
    }

    /// Neither Escape nor a press outside closes it, but its cross does.
    pub fn cross_only(mut self) -> Self {
        self.dismissible = false;
        self
    }

    pub fn build<S: 'static>(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + Clone + 'static) {
        let c = &look.c;
        let own = self.head.is_some();
        let mut head = col().gap(6.0).child(self.head.unwrap_or_else(|| {
            text(self.title.clone())
                .font(type_::medium(type_::UI))
                .color(look.var("--popover-foreground"))
                .wrap()
        }));
        if let Some(d) = &self.description {
            head = head.child(text(d.clone()).font(type_::UI).color(c.muted_foreground).wrap());
        }
        let cross = !self.alert && self.cross;
        let mut card = shadows(col(), look.shadow("--shadow-floating"))
            .w_full()
            .max_w(self.width)
            .padding(20.0)
            .gap(16.0)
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
            // The glyph's own corner sits 20px in, so its 24px button starts 4 further out.
            card = card.child(button.pin(None, Some(16.0), Some(16.0), None));
        }
        let role = if self.alert { "alertdialog" } else { "dialog" };
        headless::Dialog::new(self.key)
            .open(true)
            .role(role)
            .label(self.title)
            .description(self.description.unwrap_or_default())
            .click_outside(self.dismissible && !self.alert)
            .close_disabled(!self.dismissible)
            .scrim(
                rune::el()
                    .fill(Color::BLACK.alpha(0.5))
                    .transition(Transition::opacity()),
            )
            .layer_box(col().padding(16.0).center())
            .content(popover_surface(look, card).transition(Transition::scale(0.95)))
            .on_close_tx(close)
            .build(layer);
    }
}
