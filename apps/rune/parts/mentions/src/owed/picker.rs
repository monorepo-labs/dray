//! For `ui-kit` (`PickerMenu.tsx`): the list that opens over the composer. It
//! never takes focus, so typing goes on filtering it.

use rune::{Color, El, LoopSpec, ScrollSpec, Transition, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{SHADOW_MD, kbd, shadows};
use ui_base::theme::Theme;
use ui_base::{fade, radius, type_};

const ROW: f32 = 32.0;
const SHOWN: f32 = 7.0;
/// The framed list's inset, all round.
const INSET: f32 = 4.0;
/// Between the card and the list, and the list and its hint.
const GAP: f32 = 6.0;
/// The heavier `--picker` wash takes a lighter blur than a menu's.
const BLUR: f32 = 16.0;

/// What a row holds, given the ink its words take. Rune hands no colour down.
pub type Row<'a> = Box<dyn FnOnce(Color) -> Vec<El> + 'a>;

pub struct Group<'a> {
    pub label: Option<&'static str>,
    pub rows: Vec<Row<'a>>,
}

pub struct Picker<'a> {
    pub look: &'a Theme,
    /// The scroller's key, and what each row's starts with.
    pub key: String,
    /// Read out in place of a title.
    pub label: &'static str,
    pub groups: Vec<Group<'a>>,
    /// Counted across the groups.
    pub active: usize,
    /// On the page with no surface, below an empty new task's box.
    pub bare: bool,
    pub loading: bool,
    pub note: Option<&'static str>,
    /// A row above the list that does not scroll.
    pub header: Option<El>,
    /// Whether ⌘⏎ picks and stays.
    pub add_another: bool,
}

impl Picker<'_> {
    /// `wire` gives row `index` its press and its hover.
    pub fn build(self, wire: impl Fn(usize, El) -> El) -> El {
        let (look, bare) = (self.look, self.bare);
        let c = &look.c;
        let rows: usize = self.groups.iter().map(|g| g.rows.len()).sum();

        let hint = (rows > 0).then(|| self.hint());
        let header = self.header;
        let inset = if bare { 0.0 } else { INSET };
        let list = col()
            .key(self.key.clone())
            .w_full()
            .max_h(ROW * SHOWN + inset * 2.0)
            .padding(inset)
            .scroll(ScrollSpec::default())
            .scroll_margin(inset)
            .focusable(false)
            .busy(self.loading);
        let list = match rows > 0 || self.loading {
            true => list.role("listbox").label(self.label),
            false => list.role("status"),
        };
        let list = match (rows, self.loading) {
            (0, true) => list.child(skeleton(look)),
            (0, false) => list.child(
                row().h(ROW).px(8.0).items_center().child(
                    text(self.note.unwrap_or_default())
                        .font(type_::UI)
                        .color(c.muted_foreground),
                ),
            ),
            _ => {
                let mut index = 0;
                let mut after_label = false;
                list.children(self.groups.into_iter().enumerate().map(|(g, group)| {
                    let mut section = col().key(format!("{}/group-{g}", self.key)).w_full();
                    if g > 0 {
                        section = section.mt(8.0);
                    }
                    if after_label {
                        // Its own pixel, and the padding below it.
                        section = section.pt(9.0).child(dotted(look));
                    }
                    after_label = group.label.is_some();
                    let label = group.label.map(|label| {
                        row()
                            .px(8.0)
                            .pb(2.0)
                            .child(text(label).font(type_::UI).color(fade(c.muted_foreground, 0.5)))
                    });
                    section.children(label).children(group.rows.into_iter().map(|content| {
                        let i = index;
                        index += 1;
                        let ink = match i == self.active {
                            true => look.var("--accent-foreground"),
                            false => c.foreground,
                        };
                        let row = option(look, format!("{}/{i}", self.key), i == self.active, bare);
                        wire(i, row.children(content(ink)))
                    }))
                }))
            }
        };
        let header = header.map(|h| match bare {
            true => row().w_full().pb(4.0).child(h),
            false => row().w_full().padding(INSET).pb(0.0).child(h),
        });
        let body = col().w_full().children(header).child(list);
        let boxed = if bare { body } else { frame(look, body) };

        let menu = col()
            .key(format!("{}/menu", self.key))
            .w_full()
            .preserve_focus_on_press(true)
            .transition(Transition::none())
            .instant_changes()
            .gap(GAP);
        match bare {
            // The card's own padding already stands between them there, and
            // with no edge to see it reads as a gap.
            // Under the box rather than hung off it, so the page grows with the
            // list and scrolls to it in a short window.
            true => menu.mt(-GAP).child(boxed).children(hint),
            false => menu
                .pin_frac(Some(0.0), None, None, Some(1.0))
                .offset(0.0, -GAP)
                .children(hint)
                .child(boxed),
        }
    }

    /// The keys, on the side away from the input.
    fn hint(&self) -> El {
        let look = self.look;
        let c = &look.c;
        let faint = fade(c.muted_foreground, 0.5);
        // React groups them in a `<kbd>`, which the browser sets in mono.
        let word = |word: &str| text(word).font(type_::UI.mono()).color(faint).ml(2.0);
        let keys = |caps: Vec<El>, name: &str| row().gap(4.0).items_center().children(caps).child(word(name));
        let command = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        let hint = row()
            .w_full()
            .gap(12.0)
            .px(6.0)
            .py(4.0)
            .items_center()
            .radius(radius::LG)
            .child(keys(vec![kbd(look, "↑"), kbd(look, "↓")], "navigate"))
            .child(keys(vec![enter(look)], "select"))
            .children(
                self.add_another
                    .then(|| keys(vec![kbd(look, command), enter(look)], "add another")),
            );
        // Over the transcript the words need something behind them.
        match self.bare {
            true => hint,
            false => hint.fill(c.background),
        }
    }
}

fn frame(look: &Theme, body: El) -> El {
    let c = &look.c;
    let surface = body
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .border(1.0, c.hairline_strong)
        .border_layout()
        .fill(c.picker);
    let surface = match c.picker.a < 1.0 {
        true => surface.backdrop_blur(BLUR),
        false => surface,
    };
    // Apart from the surface, whose clip would cut its own shadow off.
    let shadow = col().w_full().radius(radius::XL).shadow_outside();
    shadows(shadow, SHADOW_MD).child(surface)
}

fn option(look: &Theme, key: String, active: bool, bare: bool) -> El {
    let fill = match (active, bare) {
        (false, _) => Color::TRANSPARENT,
        (true, true) => look.c.veil_strong,
        (true, false) => look.var("--accent"),
    };
    row()
        .key(key)
        .role("option")
        .a11y_selected(active)
        .focusable(false)
        .w_full()
        .h(ROW)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::LG)
        .cursor(rune::Cursor::Pointer)
        .fill(fill)
}

fn enter(look: &Theme) -> El {
    row()
        .size(20.0, 20.0)
        .center()
        .radius(radius::SM)
        .fill(look.c.muted)
        .child(icon(&lucide::CORNER_DOWN_LEFT, 12.0).color(look.c.muted_foreground))
}

/// Set off by a rule only after a labelled group. The rest are apart by their gap.
fn dotted(look: &Theme) -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h(1.0)
        .border(1.0, fade(look.c.border, 0.4))
        .border_dash(1.0, 1.0)
}

/// The shape of rows on their way, uneven as titles are.
fn skeleton(look: &Theme) -> El {
    let quiet = look.c.muted_foreground;
    let pulse = |e: El| e.looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0));
    let bar = |w: f32, ink| pulse(el().size(w, 12.0).radius(4.0).fill(ink));
    let line = |width: f32| {
        row()
            .h(ROW)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(pulse(el().size(14.0, 14.0).radius(7.0).fill(fade(quiet, 0.2))))
            .child(bar(56.0, fade(quiet, 0.2)))
            .child(bar(width, fade(quiet, 0.1)))
    };
    col().a11y_hidden().children([176.0, 112.0, 144.0].map(line))
}
