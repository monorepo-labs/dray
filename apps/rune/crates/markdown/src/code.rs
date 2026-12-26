//! A block of code (`codePlugin.ts`, and Streamdown's card as `App.css` cuts it down).

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use rune::{Cursor, Curve, El, ScrollSpec, Tx, col, el, rich};
use rune_kit_core::ScrollBar;
use ui_base::App;
use ui_code::{CODE_THEME_KEY, CodeLook, highlight_fence};
use ui_icons::lucide;
use ui_theme::{SCROLL_BAR, fade, radius, type_};

use crate::render::Draw;
use crate::state::{self, Reading};

/// Its padding and its border, which takes room of its own.
const PAD: f32 = 17.0;
/// The tallest a block stands before it scrolls: Streamdown's 400px and the border.
const TALLEST: f32 = 402.0;

impl Draw<'_> {
    /// `code` in its box, scrolling where it is too wide or tall, with a copy
    /// button while hovered.
    pub fn code(&self, code: &str, lang: Option<&str>) -> El {
        let id = self.next();
        let c = &self.look.c;
        let shown = code.trim_end_matches('\n');
        let lang = lang.unwrap_or_default();
        // Only the last can still grow. `Fences` lets go of all but a few.
        let growing = self.app.is_some() && self.open_code.as_deref() == Some(code);
        let colours = if growing {
            let held = self.reading.and_then(|r| r.fences.get(self.key));
            held.map(|g| g.fences.colours(lang, shown))
        } else {
            Some(highlight_fence(lang, shown))
        };
        let paint = CodeLook::new(self.look, self.app.and_then(|app| app.prefs.str(CODE_THEME_KEY)));
        let spans = colours.unwrap_or_default().spans(&paint);
        // The theme's own ink is on its tokens, which plain words have none of.
        let ink = if spans.is_empty() { c.foreground } else { paint.plain() };
        let text = rich(shown, spans)
            .font(type_::CODE)
            .color(ink)
            .by_line()
            .selectable(true)
            .selection_color(c.primary.alpha(0.25))
            .copy_breaks(2, 2);
        self.widen(|| rune::text::measure(shown, &[], type_::CODE, None).0 + 2.0 * PAD);
        let bar = self.look.scroll_bar();
        let scroll = self.scroller(&id, growing);
        let height = shown.split('\n').count() as f32 * type_::CODE.line_height + 2.0 * PAD;
        // Each bar takes its room from the box, as a browser's does.
        let longest = shown
            .lines()
            .max_by_key(|line| line.chars().count())
            .unwrap_or_default();
        let wide = rune::text::measure(longest, &[], type_::CODE, None).0 + 2.0 * PAD;
        let taken = |over: bool| if over { SCROLL_BAR } else { 0.0 };
        let beside = taken(height > TALLEST);
        let below = taken(wide + beside > self.place.get().room);
        let height = height + below;
        let inside = col().padding(PAD).pr(PAD + beside).pb(PAD + below).child(text);
        let scroll = if height > TALLEST || growing {
            // One still being written keeps its newest line in view, from before
            // it has more than fits: Rune holds a list to its end only from then.
            let spec = if growing {
                ScrollSpec::stick_bottom()
            } else {
                ScrollSpec::default()
            };
            let scroll = scroll.h(height.min(TALLEST)).scroll(spec).scroll_xy().child(inside);
            scroll.scroll_bars_xy_styled(bar, bar.horizontal())
        } else {
            scroll.scroll_x().child(inside).scroll_bar_styled(bar.horizontal())
        };
        let mut card = col()
            .key(id.clone())
            .w_full()
            .role("code")
            .radius(radius::MD)
            .clip_rounded(radius::MD)
            .border(1.0, c.border)
            .hover_group()
            .child(scroll)
            .child(self.copy_code(&id, code));
        if growing {
            let (key, lang, code) = (self.key.to_string(), lang.to_string(), shown.to_string());
            let grown = el()
                .key(format!("{id}/grown/{}", shown.len()))
                .pin(Some(0.0), Some(0.0), None, None)
                .on_mount(move |app: &mut App, _: &mut Tx| grow(app, &key, &lang, &code));
            card = card.child(grown);
        } else if self.app.is_some() {
            card = card.child(self.placed(&id));
        }
        card
    }

    fn copy_code(&self, id: &str, code: &str) -> El {
        let c = &self.look.c;
        let copied = self.reading.is_some_and(|r| r.is_copied(id));
        let glyph = if copied { &lucide::CHECK } else { &lucide::COPY };
        let (own, code) = (id.to_string(), code.to_string());
        let button = el()
            .key(format!("{id}/copy"))
            .role("button")
            .label("Copy Code")
            .help("Copy Code")
            .padding(6.0)
            .radius(radius::MD)
            .hover_group()
            .hover_fill(fade(c.muted, 0.6))
            .child(
                rune::icon(glyph, 14.0)
                    .color(c.muted_foreground)
                    .group_color(c.foreground),
            );
        let button = if self.streaming {
            button.cursor(Cursor::NotAllowed).opacity(0.5)
        } else {
            let press = move |app: &mut App, tx: &mut Tx| state::copy(app, &own, &own, code.clone(), tx);
            button.cursor(Cursor::Pointer).on_press(press)
        };
        el().key(format!("{id}/copying"))
            .pin(None, Some(17.0), Some(9.0), None)
            .radius(radius::MD)
            .backdrop_blur(8.0)
            .group_opacity(0.0, 1.0)
            .group_motion(Curve::ease_in_out(0.15), Curve::ease_in_out(0.15))
            .child(button)
    }
}

/// Notes the fence `code` of the message `key` as it stands, and colours it
/// once it rests.
fn grow(app: &mut App, key: &str, lang: &str, code: &str) {
    let growing = app.part_mut::<Reading>().fences.entry(key.to_string()).or_default();
    growing.fences.grew(lang, code, now());
    if !std::mem::replace(&mut growing.timed, true) {
        rest(app, key.to_string());
    }
}

fn rest(app: &App, key: String) {
    let due = |app: &App| app.part::<Reading>()?.fences.get(&key)?.fences.due();
    let wait = due(app).map_or(0.0, |due| (due - now()).max(0.0));
    state::later(app, Duration::from_secs_f64(wait), move |app, _| {
        let reading = app.part_mut::<Reading>();
        let Some(growing) = reading.fences.get_mut(&key) else {
            return;
        };
        let moved = growing.fences.settle(now());
        growing.timed = growing.fences.due().is_some();
        let more = growing.timed;
        if moved {
            reading.touch_message(&key);
        }
        if more {
            rest(app, key);
        }
    });
}

/// Seconds since some moment, the same one all along.
fn now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}
