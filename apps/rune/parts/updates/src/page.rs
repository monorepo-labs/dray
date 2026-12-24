//! A release's bigger features after an update, over the whole window: the
//! site's blue closing band and its stripes, and a white card per highlight
//! (`WhatsNewPage.tsx`). The app raised it rather than the reader, so every way
//! out is the same answer.

use rune::{Color, Cursor, Curve, Easing, El, Icon, ScrollSpec, TextStyle, Transition, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, animate_in, headless};
use ui_base::shell::TITLEBAR;
use ui_base::theme::fade;
use ui_base::{Action, App, Page};
use ui_updates::changelog::{Highlight, Media};

use crate::{faces, media, stripes};

const BLUE: u32 = 0x1612F8;
/// Tailwind's `lg`, under which the page gives up its indents and its pairs.
const LG: f32 = 1024.0;
const COLUMN: f32 = 1120.0;
const GAP: f32 = 16.0;

static UP_RIGHT: Icon = Icon::svg(
    "whats-new-up-right",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 17 17 7M7 7h10v10"/></svg>"#,
);
static GO: Icon = Icon::svg(
    "whats-new-go",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"><path d="M5 12h14M13 6l6 6-6 6"/></svg>"#,
);
static ON: Icon = Icon::svg(
    "whats-new-on",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"><path d="M4 12h14M12 5l7 7-7 7"/></svg>"#,
);

/// The cards' own ink, whatever the theme.
fn ink() -> Color {
    Color::srgb(0x0A0A0A)
}

const fn type_of(size: f32, line_height: f32, tracking: f32) -> TextStyle {
    TextStyle {
        line_height,
        tracking: tracking * size,
        ..TextStyle::new(size, 400.0)
    }
}

const LABEL: TextStyle = type_of(11.0, 14.0, 0.06);

/// Where a highlight's action goes, by the `target` its feed gives.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    NewTask,
    NewBot,
    Settings(&'static str),
    Web(String),
}

/// Every tab Settings has on a desktop, by id (`lib/settingsTabs.ts`).
const TABS: [&str; 19] = [
    "servers",
    "sandboxes",
    "projects",
    "import",
    "accounts",
    "cloud",
    "secrets",
    "transcription",
    "appearance",
    "spaces",
    "integrations",
    "browser",
    "shortcuts",
    "island",
    "labs",
    "composer",
    "breaks",
    "changelog",
    "about",
];

impl Target {
    /// `None` for one this build does not know, which then draws no link.
    fn read(target: &str) -> Option<Target> {
        match target {
            "new-task" => Some(Target::NewTask),
            "new-bot" => Some(Target::NewBot),
            url if url.starts_with("https://") => Some(Target::Web(url.into())),
            other => {
                let tab = other.strip_prefix("settings/")?;
                TABS.iter().find(|t| **t == tab).map(|t| Target::Settings(t))
            }
        }
    }

    fn go(&self, app: &mut App, tx: &mut Tx) {
        crate::close_whats_new(app);
        match self {
            Target::NewTask => app.act(Action::Go(Page::NewTask), tx),
            Target::NewBot => app.act(Action::Go(Page::NewBot), tx),
            Target::Settings(tab) => app.act(Action::OpenSettings(tab), tx),
            // The system's browser: a page off drayhq.com may want the reader signed in.
            Target::Web(url) => {
                if let Err(e) = tx.open_url(url) {
                    log::warn!("could not open a link: {e:?}");
                }
            }
        }
    }
}

/// Floats the page over the window.
pub fn float(app: &App, highlights: &[Highlight]) {
    let page = view(app, highlights)
        // The page itself, not Continue, which would wear a focus ring nobody asked for.
        .focusable(true)
        .autofocus()
        .no_focus_ring();
    let scrim = el().fill(Color::BLACK.alpha(0.5));
    app.float(|layer| {
        headless::Dialog::new("whats-new-page")
            .open(true)
            .label("New in Dray")
            .click_outside(false)
            .layer_box(el())
            .scrim(animate_in(scrim, Transition::opacity()))
            .content(animate_in(page, Transition::scale(0.95)))
            .on_close(crate::close_whats_new)
            .build(layer)
    });
}

fn view(app: &App, highlights: &[Highlight]) -> El {
    let (width, _) = app.window.get().size;
    let column = (width - 80.0).min(COLUMN);
    let wide = width >= LG;
    let features = highlights.iter().filter(|h| !h.required()).count();
    // A required card is something to do, not something new.
    let words = match features {
        0 | 1 => "New in Dray.".to_string(),
        n => format!("{n} new things in Dray."),
    };
    let heading = text(words)
        .role("heading")
        .font(TextStyle {
            weight: 300.0,
            ..type_of(36.0, 40.0, -0.03)
        })
        .color(Color::WHITE)
        .wrap();
    let heading = row()
        .mt(14.0)
        .mb(40.0)
        .pl(if wide { 102.0 } else { 0.0 })
        .child(heading);

    let half = (column - GAP) / 2.0;
    let mut slots: Vec<El> = highlights
        .iter()
        .enumerate()
        .filter(|(_, h)| !h.required())
        .map(|(i, h)| card(app, i, h, half))
        .collect();
    if features % 2 == 1 {
        slots.push(slot_continue(app).w(half));
    }
    let mut grid = col().gap(GAP);
    for (i, h) in highlights.iter().enumerate().filter(|(_, h)| h.required()) {
        grid = grid.child(required(app, i, h, column, wide));
    }
    let mut slots = slots.into_iter();
    while let (Some(left), right) = (slots.next(), slots.next()) {
        grid = grid.child(row().gap(GAP).items_stretch().child(left).children(right));
    }
    if features.is_multiple_of(2) {
        grid = grid.child(row_continue(app, wide));
    }
    let main = col()
        .key("whats-new-page/scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .justify_center()
                .px(40.0)
                .pt(24.0)
                .pb(48.0)
                .child(col().w(column).child(heading).child(grid)),
        );
    col()
        .w_full()
        .h_full()
        .fill(Color::srgb(BLUE))
        .color(Color::WHITE)
        .on_pointer_move_local(stripes::moved)
        .on_hover_change(|app: &mut App, over, tx: &mut Tx| {
            if !over {
                stripes::left(app, tx);
            }
        })
        .child(stripes::view(app))
        .child(titlebar(app))
        .child(main)
}

/// A title on as many lines as it takes, each about as long (`text-balance`),
/// and cut at `lines`.
fn title(app_text: String, style: TextStyle, room: f32, lines: usize) -> El {
    let height = |width: f32| rune::text::measure(&app_text, &[], style, Some(width)).1;
    let tall = height(room);
    let (mut short, mut enough) = (room / 2.0, room);
    if tall > style.line_height * 1.5 {
        while enough - short > 1.0 {
            let mid = (short + enough) / 2.0;
            if height(mid) > tall {
                short = mid;
            } else {
                enough = mid;
            }
        }
    }
    text(app_text)
        .role("heading")
        .font(style)
        .color(ink())
        .wrap()
        .max_lines(lines)
        .max_w(enough.ceil())
}

/// One feature: its title, any action as a small link, and the picture held to
/// the card's foot, so a row's pictures line up whatever their titles' lengths.
fn card(app: &App, i: usize, h: &Highlight, width: f32) -> El {
    let style = type_of(20.0, 28.0, -0.01);
    let mut words = col()
        .gap(12.0)
        .padding(24.0)
        .child(title(h.item.heading(), style, width - 48.0, 2));
    if let Some((label, target)) = action(h) {
        let rest = ink().alpha(0.7);
        let tint = |e: El| e.color(rest).group_color(ink());
        let link = row()
            .key(format!("whats-new-page/action/{i}"))
            .role("button")
            .label(label.clone())
            .self_start()
            .items_center()
            .gap(6.0)
            .hover_group()
            .cursor(Cursor::Pointer)
            .no_focus_ring()
            .child(tint(text(label.to_uppercase()).font(LABEL.mono())))
            .child(tint(icon(&UP_RIGHT, 12.0)))
            .on_press(move |app: &mut App, tx: &mut Tx| target.go(app, tx));
        words = words.child(link);
    }
    let picture = h.item.media.first().map(|m| art(app, m, width));
    col()
        .role("article")
        .w(width)
        .fill(Color::WHITE)
        .child(words)
        .child(el().grow(1.0))
        .children(picture)
}

fn action(h: &Highlight) -> Option<(String, Target)> {
    let action = h.action()?;
    Some((action.label.clone(), Target::read(&action.target)?))
}

/// Something the reader must do: the whole row, a black "Action needed" ahead of
/// the title, the action as a filled button, and the picture beside the words.
fn required(app: &App, i: usize, h: &Highlight, width: f32, wide: bool) -> El {
    let half = if wide { width / 2.0 } else { width };
    let style = type_of(24.0, 32.0, -0.01);
    let tag = row()
        .self_start()
        .px(8.0)
        .py(4.0)
        .fill(ink())
        .child(text("ACTION NEEDED").font(LABEL).color(Color::WHITE));
    let mut words =
        col()
            .w(half)
            .gap(16.0)
            .padding(24.0)
            .child(tag)
            .child(title(h.item.heading(), style, half - 48.0, 3));
    if let Some((label, target)) = action(h) {
        let button = row()
            .key(format!("whats-new-page/action/{i}"))
            .role("button")
            .label(label.clone())
            .self_start()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .fill(ink())
            .hover_fill(Color::srgb(0x262626))
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 0.0, ink().alpha(0.4))
            .child(text(label.to_uppercase()).font(LABEL).color(Color::WHITE))
            .child(icon(&GO, 12.0).color(Color::WHITE))
            .on_press(move |app: &mut App, tx: &mut Tx| target.go(app, tx));
        // Held to the foot. The gap above the grower is the column's own already.
        words = words.child(el().grow(1.0).mt(-16.0)).child(button);
    }
    let picture = h
        .item
        .media
        .first()
        .map(|m| col().w(half).child(el().grow(1.0)).child(art(app, m, half)));
    let card = if wide { row().items_stretch() } else { col() };
    card.role("article")
        .w(width)
        .fill(Color::WHITE)
        .child(words)
        .children(picture)
}

/// Whether Continue is under the pointer, which slides its arrow.
#[derive(Default)]
struct Over(bool);

fn continue_button(app: &App, e: El, words: El, arrow_first: bool) -> El {
    let over = app.part::<Over>().is_some_and(|o| o.0) && !app.window.get().reduced_motion;
    let arrow = icon(&ON, 20.0)
        .color(Color::WHITE)
        .offset(if over { 6.0 } else { 0.0 }, 0.0)
        .offset_motion(Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0)));
    let e = e
        .key("whats-new-page/continue")
        .role("button")
        .label("Continue")
        .hover_fill(Color::WHITE.alpha(0.1))
        .cursor(Cursor::Pointer)
        .focus_ring(1.0, 0.0, Color::WHITE.alpha(0.5))
        .on_hover_change(|app: &mut App, over, _: &mut Tx| app.part_mut::<Over>().0 = over)
        .on_press(|app: &mut App| {
            app.part_mut::<Over>().0 = false;
            crate::close_whats_new(app);
        });
    if arrow_first {
        e.child(row().w_full().justify_end().child(arrow)).child(words)
    } else {
        e.child(words).child(arrow)
    }
}

fn continue_words(size: f32, line: f32, tracking: f32) -> El {
    text("Continue").font(type_of(size, line, tracking)).color(Color::WHITE)
}

/// Continue beside a card: a white hairline keeps it reading as the row's second.
fn slot_continue(app: &App) -> El {
    let e = col()
        .min_h(192.0)
        .justify_between()
        .padding(32.0)
        .border(1.0, Color::WHITE.alpha(0.4));
    continue_button(app, e, continue_words(28.0, 36.0, -0.02), true)
}

/// Continue on a row of its own, its label starting where the heading's ink does.
fn row_continue(app: &App, wide: bool) -> El {
    let e = row()
        .w_full()
        .h(96.0)
        .items_center()
        .justify_between()
        .pl(if wide { 104.0 } else { 0.0 })
        .pr(32.0);
    continue_button(app, e, continue_words(24.0, 32.0, -0.01), false)
}

/// A highlight's picture, or what the app draws live in place of it.
fn art(app: &App, m: &Media, width: f32) -> El {
    if faces::is_live(&m.url) {
        return faces::view(app, &m.alt, width);
    }
    media::view(app, m, width)
}

/// The strip the window is dragged by, with its buttons off a Mac.
fn titlebar(app: &App) -> El {
    let bar = row().w_full().h(TITLEBAR).items_center().justify_end().window_drag();
    if cfg!(target_os = "macos") {
        return bar;
    }
    let look = app.look();
    let windows = cfg!(target_os = "windows");
    let ink = look.c.foreground;
    let soft = (fade(ink, 0.1), ink);
    let red = (Color::srgb(0xe81123), Color::WHITE);
    let button = |name: &str, glyph, size, (fill, lit): (Color, Color), act: fn(&mut App, &mut Tx)| {
        let e = Button::new(format!("whats-new-page/{name}"))
            .name(name)
            .icon(glyph)
            .icon_size(size)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .muted()
            .hover_ink(if windows { lit } else { ink })
            .build(look)
            .on_press(act);
        if windows {
            e.size(44.0, TITLEBAR).radius(0.0).hover_fill(fill)
        } else {
            e
        }
    };
    let maximize = |name, glyph| button(name, glyph, 14.0, soft, |_, tx| tx.toggle_maximized());
    let maximize = if app.window.get().maximized {
        maximize("Restore", &lucide::COPY).scale_xy(-1.0, 1.0)
    } else {
        maximize("Maximize", &lucide::SQUARE)
    };
    bar.child(
        row()
            .items_center()
            .gap(if windows { 0.0 } else { 2.0 })
            .child(button("Minimize", &lucide::MINUS, 16.0, soft, |_, tx| tx.minimize()))
            .child(maximize)
            .child(button("Close", &lucide::X, 16.0, red, |_, tx| tx.request_quit())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_this_build_does_not_know_draws_no_link() {
        assert_eq!(Target::read("new-task"), Some(Target::NewTask));
        assert_eq!(Target::read("new-bot"), Some(Target::NewBot));
        assert_eq!(Target::read("settings/servers"), Some(Target::Settings("servers")));
        let url = "https://drayhq.com/docs";
        assert_eq!(Target::read(url), Some(Target::Web(url.into())));
        for odd in ["settings/hats", "settings/", "http://drayhq.com", "servers", ""] {
            assert_eq!(Target::read(odd), None, "{odd}");
        }
    }
}
