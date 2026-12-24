//! The window a signed-out reader sees instead of the app (`components/SignInGate.tsx`):
//! black, the site's striped tiles along the bottom, and the three ways in as cards.
//! Always dark, whatever the theme, since it is the brand's own page, so the
//! colours here are React's own literals.

use rune::{
    Color, Cursor, Curve, Easing, El, Icon, LoopSpec, Shape, TextCase, TextStyle, Tx, canvas, col, el, icon, row, text,
};
use ui_base::kit::{brand_cards, brand_heading, brand_indent, brand_tiles};
use ui_base::shell::TITLEBAR;
use ui_base::{App, Place, window_controls};

use crate::gate::{self, Choose, Method, View};
use crate::marks;

/// Tailwind's `transition-colors`.
const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));
const CARD: u32 = 0x1c1c1c;
const CARD_LIT: u32 = 0x242424;

/// The gate over the whole window, or its empty frame before there is anything to say.
pub fn page(app: &App, view: Option<View>) -> El {
    let window = app.window.get().size;
    let header = row()
        .key("gate/titlebar")
        .w_full()
        .h(TITLEBAR)
        .items_center()
        .justify_end()
        .window_drag()
        .children(app.draw(Place::MuteButton))
        .children(window_controls(app));
    let body = view.map(|view| {
        let words = col().w_full().max_w(960.0).children(body(&view, window.0));
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .px(40.0)
            .pb(40.0)
            .child(words)
    });
    col()
        .key("sign-in-gate")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .fill(Color::BLACK)
        .child(brand_tiles(window))
        .child(header)
        .children(body)
}

fn body(view: &View, window: f32) -> Vec<El> {
    match view {
        View::Waiting { method, finishing } => waiting(*method, *finishing, window),
        View::Choose(choose) => ways_in(choose, window),
    }
}

fn waiting(method: Method, finishing: bool, window: f32) -> Vec<El> {
    let name = match method {
        Method::GitHub => "GitHub",
        Method::Google => "Google",
        Method::Email => "email",
    };
    let (heading, wait) = if finishing {
        ("Finishing sign-in.", "Finishing sign-in")
    } else {
        ("Finish signing in in your browser.", "Waiting for your browser")
    };
    // Too late to cancel once the browser is back: the site is already re-keying
    // this machine's link.
    let act = |card: Card, act: fn(&mut App, &mut Tx)| if finishing { card.dim() } else { card.on_press(act) };
    vec![
        label(format!("Signing in with {name}"), false, window),
        brand_heading(heading, window),
        brand_cards([
            Card::new("wait", spinner(), wait).build(),
            act(
                Card::new("again", ink(&marks::OPEN, 28.0), "Open again"),
                gate::open_again,
            )
            .build(),
            act(Card::new("cancel", ink(&marks::CLOSE, 28.0), "Cancel"), |app, _| {
                gate::cancel(app)
            })
            .build(),
        ]),
    ]
}

/// The two lines over the cards.
fn words(view: &Choose) -> (&str, &'static str) {
    if view.offline {
        let label = match view {
            Choose { required: true, .. } => RUNNING,
            Choose { revoked: true, .. } => "You've been signed out",
            _ => "Welcome to Dray",
        };
        (label, "Check your connection, or skip for now.")
    } else if let Some(error) = &view.error {
        (error, "Pick an account to try again.")
    } else if view.required {
        (RUNNING, "Sign in to keep using Dray.")
    } else if view.revoked {
        (
            "You've been signed out",
            "Sign in again. Your agents are still running.",
        )
    } else {
        ("Welcome to Dray", "Pick an account to sign in with.")
    }
}

/// True as said: the agents run in the background server, never this window.
const RUNNING: &str = "Your agents are still running in the background";

fn ways_in(view: &Choose, window: f32) -> Vec<El> {
    let (said, heading) = words(view);
    let way = |method: Method, icon: El, name: &'static str| {
        let card = Card::new(method.id(), icon, name).tag(view.last_used == Some(method));
        if method == Method::Email && view.email_off {
            card.off("Coming in the next few days")
        } else {
            card.corner().on_press(move |app, _| gate::pick(app, method))
        }
        .build()
    };
    let mut cards = vec![
        way(Method::GitHub, ink(&marks::GITHUB, 40.0), "GitHub"),
        way(Method::Google, icon(&marks::GOOGLE, 40.0), "Google"),
        way(Method::Email, ink(&marks::MAIL, 40.0), "Email"),
    ];
    if view.offline && view.can_skip {
        let skip = Card::new("skip", ink(&marks::ARROW, 28.0), "Skip for now");
        cards.push(skip.on_press(|app, _| gate::skip(app)).build());
    }
    let mut page = vec![
        label(said.to_string(), !view.offline && view.error.is_some(), window),
        brand_heading(heading, window),
        brand_cards(cards),
    ];
    // Online, a way past the gate that doesn't compete with the three ways in
    // (#1590). Offline it is the fourth card above.
    if !view.offline && view.can_skip {
        page.push(quiet_skip(window));
    }
    page
}

/// The label's own type: 11px capitals, spaced out.
const SMALL: TextStyle = TextStyle::new(11.0, 400.0).mono().lh(14.0).tracking(0.06 * 11.0);

fn white(alpha: f32) -> Color {
    Color::WHITE.alpha(alpha)
}

/// An icon at 90%, where the cards' labels are at 80%.
fn ink(i: &'static Icon, size: f32) -> El {
    icon(i, size).color(white(0.9))
}

fn label(said: String, danger: bool, window: f32) -> El {
    let color = if danger { Color::srgb(0xff6467) } else { white(0.5) };
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .pl(brand_indent(window))
        .child(mark(color))
        .child(
            text(said)
                .font(SMALL)
                .color(color)
                .text_case(TextCase::Uppercase)
                .wrap()
                .shrink(),
        )
}

/// Dray's mark, 11 by 14. Beside words too long for one line it gives up width
/// in its share, as an SVG does in React's row.
fn mark(color: Color) -> El {
    let (w, h) = (159.0, 200.0);
    let shape = Shape::new().fill_svg(marks::DRAY, color).view_box(w, h);
    let mark = canvas(shape).w_full().aspect_ratio(w / h);
    row().flex_basis(11.0).shrink().h(14.0).items_center().child(mark)
}

type Press = Box<dyn Fn(&mut App, &mut Tx)>;

/// One card. Without a press it only says something, like the waiting one.
struct Card {
    key: &'static str,
    icon: El,
    name: &'static str,
    detail: Option<&'static str>,
    tag: bool,
    corner: bool,
    dim: bool,
    press: Option<Press>,
}

impl Card {
    fn new(key: &'static str, icon: El, name: &'static str) -> Card {
        Card {
            key,
            icon,
            name,
            detail: None,
            tag: false,
            corner: false,
            dim: false,
            press: None,
        }
    }

    /// The site's "Last used" tag.
    fn tag(self, tag: bool) -> Card {
        Card { tag, ..self }
    }

    fn corner(self) -> Card {
        Card { corner: true, ..self }
    }

    /// Greys out one that can't be used right now.
    fn dim(self) -> Card {
        Card { dim: true, ..self }
    }

    /// Fades a way in that isn't open yet, leaving its detail and tag readable, as the site does.
    fn off(self, detail: &'static str) -> Card {
        Card {
            detail: Some(detail),
            ..self
        }
    }

    fn on_press(self, press: impl Fn(&mut App, &mut Tx) + 'static) -> Card {
        Card {
            press: Some(Box::new(press)),
            ..self
        }
    }

    fn build(self) -> El {
        const NAME: TextStyle = TextStyle::new(17.0, 400.0).lh(24.0).tracking(-0.17);
        const DETAIL: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
        let off = self.detail.is_some();
        let top = row()
            .w_full()
            .items_start()
            .justify_between()
            .child(self.icon)
            .children(self.corner.then(|| icon(&marks::CORNER, 16.0).color(white(0.4))));
        let words = col()
            .shrink()
            .gap(2.0)
            .child(
                text(self.name)
                    .font(NAME)
                    .color(white(if off { 0.4 } else { 0.8 }))
                    .wrap(),
            )
            .children(self.detail.map(|d| text(d).font(DETAIL).color(white(0.4)).wrap()));
        let foot = row()
            .w_full()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gaps(8.0, 12.0)
            .child(words)
            // Wraps under the label on a card too narrow for both, still at the right.
            .children(self.tag.then(|| row().grow(1.0).justify_end().child(last_used())));
        let face = col()
            .w_full()
            .h(220.0)
            .justify_between()
            .padding(24.0)
            .fill(Color::srgb(CARD))
            .child(if off { top.layer_opacity(0.4) } else { top })
            .child(foot);
        let card = el()
            .key(format!("gate/{}", self.key))
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0);
        let Some(press) = self.press else {
            let card = card.role("group").label(self.name).child(face);
            let card = if off {
                card.disabled(true).no_disabled_cursor()
            } else {
                card
            };
            return if self.dim { card.layer_opacity(0.4) } else { card };
        };
        card.role("button")
            .label(self.name)
            .cursor(Cursor::Pointer)
            // Lit by the pointer and by keyboard focus alike, as `hover:` and `focus-visible:` are.
            .hover_group()
            .hover_motion(FADE, FADE)
            .focus_ring(1.0, 0.0, white(0.4))
            .on_press(move |app: &mut App, tx: &mut Tx| press(app, tx))
            .child(face.group_fill(Color::srgb(CARD_LIT)))
    }
}

fn last_used() -> El {
    const TAG: TextStyle = TextStyle::new(10.0, 400.0).mono().lh(12.0).tracking(0.6);
    let tag = text("Last used")
        .font(TAG)
        .color(white(0.7))
        .text_case(TextCase::Uppercase)
        .nowrap();
    // React's tag is inline: it sits on a 24px line, painted 19px high from 4px down it.
    row()
        .h(24.0)
        .pt(4.0)
        .items_start()
        .child(row().h(19.0).items_center().px(6.0).fill(white(0.1)).child(tag))
}

/// Skip without an account, in the label's own quiet type.
fn quiet_skip(window: f32) -> El {
    let (rest, lit) = (white(0.5), white(0.8));
    row()
        .key("gate/skip")
        .role("button")
        .label("Skip for now")
        .self_start()
        .mt(24.0)
        .ml(brand_indent(window))
        .items_center()
        .gap(6.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .hover_motion(FADE, FADE)
        .no_focus_ring()
        .on_press(|app: &mut App| gate::skip(app))
        .child(
            text("Skip for now")
                .font(SMALL)
                .color(rest)
                .group_color(lit)
                .text_case(TextCase::Uppercase),
        )
        .child(icon(&marks::ARROW, 12.0).color(rest).group_color(lit))
}

/// Tailwind's `animate-spin`: a quarter on a faint ring, once round a second.
fn spinner() -> El {
    el().size(28.0, 28.0)
        .child(icon(&marks::RING, 28.0).color(white(0.2)).absolute(0.0, 0.0))
        .child(
            ink(&marks::ARC, 28.0)
                .absolute(0.0, 0.0)
                .looping(LoopSpec::rotation(1.0).essential(true)),
        )
}
