//! A block of code (`codePlugin.ts`, and Streamdown's card as `App.css` cuts it down).

use std::time::{Duration, Instant};

use rune::{ColorSpan, Cursor, Curve, El, ScrollSpec, Tx, col, el, rich};
use rune_kit_core::syntax::Highlighter;
use rune_kit_core::{ScrollBar, ScrollBarStyle};
use ui_base::App;
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::render::Draw;
use crate::state::{self, Reading};

/// How long a growing block rests before it is coloured again.
const SETTLE: Duration = Duration::from_millis(150);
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
        let growing = self.streaming.then_some(self.reading).flatten();
        let coloured = growing.map_or(shown.len(), |r| r.fences.get(&id).map_or(0, |f| f.coloured));
        let text = rich(shown, Vec::new())
            .color_spans_shared(self.colours(shown, coloured, lang).into())
            .font(type_::CODE)
            .color(ui_code::plain(self.look))
            .by_line()
            .selectable(true)
            .selection_color(c.primary.alpha(0.25))
            .copy_breaks(2, 2);
        self.widest.set(
            self.widest
                .get()
                .max(rune::text::measure(shown, &[], type_::CODE, None).0 + 2.0 * PAD),
        );
        let thumb = c.border;
        let bar = ScrollBarStyle::table_overlay(thumb, fade(c.muted_foreground, 0.4));
        let scroll = col().key(format!("{id}/scroll")).w_full();
        let inside = col().padding(PAD).child(text);
        let height = shown.split('\n').count() as f32 * type_::CODE.line_height + 2.0 * PAD;
        let scroll = if height > TALLEST {
            // One still being written keeps its newest line in view.
            let spec = if self.streaming {
                ScrollSpec::stick_bottom()
            } else {
                ScrollSpec::default()
            };
            let scroll = scroll.h(TALLEST).scroll(spec).scroll_xy().child(inside);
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
        if self.streaming && self.reading.is_some() {
            let len = shown.len();
            let grown = el()
                .key(format!("{id}/grown/{len}"))
                .pin(Some(0.0), Some(0.0), None, None)
                .on_mount(move |app: &mut App, _: &mut Tx| grow(app, &id, len));
            card = card.child(grown);
        }
        card
    }

    /// The colours of `code`'s first `coloured` bytes, less a last line still being written.
    fn colours(&self, code: &str, coloured: usize, lang: Option<&str>) -> Vec<ColorSpan> {
        let Some(settled) = code.get(..coloured.min(code.len())) else {
            return Vec::new();
        };
        let done = match settled.len() == code.len() {
            true => settled.len(),
            false => settled.rfind('\n').unwrap_or(0),
        };
        let lang = lang.map(|l| l.trim().to_lowercase());
        let theme = ui_code::syntax(self.look);
        let spans = Highlighter::builtin().shared_color_spans(lang.as_deref(), settled, &theme, 0);
        let spans = spans.iter().flat_map(|s| s.iter());
        spans.filter(|s| (s.end as usize) <= done).copied().collect()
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
            .group_opacity(0.0, 1.0)
            .group_motion(Curve::ease_in_out(0.15), Curve::ease_in_out(0.15))
            .child(button)
    }
}

/// Notes that fence `id` is `len` bytes long, and colours it once it rests.
fn grow(app: &mut App, id: &str, len: usize) {
    let fence = app.part_mut::<Reading>().fences.entry(id.to_string()).or_default();
    (fence.len, fence.since) = (len, Some(Instant::now()));
    if !std::mem::replace(&mut fence.timed, true) {
        rest(app, id.to_string(), len, SETTLE);
    }
}

fn rest(app: &App, id: String, seen: usize, wait: Duration) {
    state::later(app, wait, move |app, _| {
        let reading = app.part_mut::<Reading>();
        let Some(fence) = reading.fences.get_mut(&id) else {
            return;
        };
        if fence.len != seen {
            // It grew meanwhile: wait out what is left of its own pause.
            let (len, rested) = (fence.len, fence.since.map_or(SETTLE, |since| since.elapsed()));
            return rest(app, id, len, SETTLE.saturating_sub(rested));
        }
        (fence.coloured, fence.timed) = (seen, false);
        reading.touch(&id);
    });
}
