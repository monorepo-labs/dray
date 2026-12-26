use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rune::{
    Align, Color, Cursor, Curve, Easing, El, HasPopup, Icon, Key, ScrollSpec, Shadow, Side, TextStyle, Transition, Tx,
    Vec2, col, el, icon, row, text,
};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_LG, SHADOW_MD, headless, popover_surface, shadows};

type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type OnSub<S> = Rc<dyn Fn(&mut S, Option<String>)>;
type Hover<S> = Rc<dyn Fn(&mut S, bool, &mut Tx)>;

/// Where a menu opens from.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    /// Under the element with this key, or beside it.
    Key(String, Side),
    /// At the pointer, for a right-click.
    Point(f32, f32),
}

/// One line of a menu.
#[allow(clippy::large_enum_variant)]
pub enum Entry<S: 'static> {
    Item(Item<S>),
    Label(String),
    Separator,
    /// Anything else, as wide as the menu: a slider, a note.
    El(El),
    /// A question in the menu's own type, and its two answers side by side.
    Confirm(String, [Item<S>; 2]),
}

/// What a menu's row is, which settles its mark and its room on the right.
#[derive(Clone, Copy, PartialEq)]
enum Tick {
    None,
    Check(bool),
    Radio(bool),
}

pub struct Item<S: 'static> {
    label: String,
    id: Option<String>,
    aside: Option<String>,
    drawn: Option<Box<El>>,
    corner: f32,
    lit: bool,
    detail: Option<String>,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    hint: Option<String>,
    note: Option<String>,
    digit: Option<u8>,
    trail: Option<El>,
    mark: Option<El>,
    tick: Tick,
    tint: Option<Color>,
    danger: bool,
    muted: bool,
    danger_ink: bool,
    quiet_icon: bool,
    disabled: bool,
    truncate: bool,
    max_label: Option<f32>,
    /// Set by the menu, where its width is not its rows' own.
    wrap: bool,
    pointer: bool,
    act: Option<Act<S>>,
    sub: Vec<Entry<S>>,
    sub_size: Size,
    keep_open: bool,
    title: Option<String>,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Item<S> {
        Item {
            label: label.into(),
            id: None,
            aside: None,
            drawn: None,
            corner: radius::MD,
            lit: false,
            detail: None,
            icon: None,
            lead: None,
            hint: None,
            note: None,
            digit: None,
            trail: None,
            mark: None,
            tick: Tick::None,
            tint: None,
            danger: false,
            muted: false,
            danger_ink: false,
            quiet_icon: false,
            disabled: false,
            truncate: false,
            max_label: None,
            wrap: false,
            pointer: false,
            act: None,
            sub: Vec::new(),
            sub_size: Size::default(),
            keep_open: false,
            title: None,
        }
    }

    /// What its submenu is known by, where another row may have the same label.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    fn name(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.label)
    }

    /// Fainter words right after the label, which keep their width as it is cut.
    pub fn aside(mut self, words: impl Into<String>) -> Self {
        self.aside = Some(words.into());
        self
    }

    /// The whole row as the caller draws it, padding included. The label goes on naming it.
    pub fn drawn(mut self, e: El) -> Self {
        self.drawn = Some(Box::new(e));
        self
    }

    /// How round its lit fill is, where that isn't the row's own 8.
    pub fn corner(mut self, corner: f32) -> Self {
        self.corner = corner;
        self
    }

    /// Lit without the pointer or the keys on it: what Return in the menu's search takes.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// Said on hover, where the label alone may not tell two rows apart.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What picking it does, on lines of its own under the label. Its check then
    /// ends the label's line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What stands where the icon would, for a face or a logo.
    pub fn lead(mut self, lead: El) -> Self {
        self.lead = Some(lead);
        self
    }

    /// The shortcut, or any quiet word at the row's end.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// A quiet word at the row's end, as large as its label.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// The number key that picks this row while its list is up, drawn as a cap.
    pub fn digit(mut self, digit: u8) -> Self {
        self.digit = Some(digit);
        self
    }

    /// Whatever stands at the row's end that is no plain word.
    pub fn trail(mut self, trail: El) -> Self {
        self.trail = Some(trail);
        self
    }

    /// Takes the submenu's arrow's place, for a row that has a mark to show there.
    pub fn mark(mut self, mark: El) -> Self {
        self.mark = Some(mark);
        self
    }

    /// One of several, of which one is picked.
    pub fn checked(mut self, on: bool) -> Self {
        self.tick = Tick::Radio(on);
        self
    }

    /// On or off by itself.
    pub fn checkbox(mut self, on: bool) -> Self {
        self.tick = Tick::Check(on);
        self
    }

    /// The row's fill under the pointer, where a caller writes its own `focus:bg-*`.
    pub fn tint(mut self, fill: Color) -> Self {
        self.tint = Some(fill);
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// `text-muted-foreground`, taking the full ink while lit.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// `text-destructive` on an ordinary item: red until it is lit, then like any other.
    pub fn danger_ink(mut self) -> Self {
        self.danger_ink = true;
        self
    }

    /// Where a caller writes `text-muted-foreground` on the glyph, which it keeps until lit.
    pub fn quiet_icon(mut self) -> Self {
        self.quiet_icon = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Cuts a long label with "…" where it would otherwise wrap.
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }

    /// Cuts the label past this width, however wide the menu is.
    pub fn max_label(mut self, width: f32) -> Self {
        self.max_label = Some(width);
        self.truncate()
    }

    /// The hand over the row, where React writes `cursor-pointer` on it.
    pub fn pointer(mut self) -> Self {
        self.pointer = true;
        self
    }

    pub fn on_select(mut self, act: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.act = Some(Rc::new(act));
        self
    }

    /// Leaves the menu up when picked, as Delete does to ask "Are you sure?".
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }

    /// Rows of its own beside it, on a hover, a click or Right. Given an
    /// `on_select` too, a click picks the row instead.
    pub fn submenu(mut self, entries: Vec<Entry<S>>) -> Self {
        self.sub = entries;
        self
    }

    /// How wide the submenu is, where its rows don't settle it.
    pub fn submenu_width(mut self, width: f32) -> Self {
        self.sub_size.width = Some(width);
        self
    }

    /// The least the submenu is wide.
    pub fn submenu_min_width(mut self, width: f32) -> Self {
        self.sub_size.min = Some(width);
        self
    }

    /// The most the submenu is wide.
    pub fn submenu_max_width(mut self, width: f32) -> Self {
        self.sub_size.max = Some(width);
        self
    }

    /// The submenu scrolls past this height.
    pub fn submenu_max_height(mut self, height: f32) -> Self {
        self.sub_size.max_height = Some(height);
        self
    }
}

impl<S: 'static> From<Item<S>> for Entry<S> {
    fn from(item: Item<S>) -> Self {
        Entry::Item(item)
    }
}

/// How wide a menu is.
#[derive(Clone, Copy)]
enum Width {
    /// The trigger's, or its rows' where there is none.
    Trigger,
    /// Its rows'.
    Rows,
    Exact(f32),
}

/// `dropdown-menu.tsx` and `context-menu.tsx`, which draw alike.
///
/// The caller holds whether it is open, and which submenu is; `on_sub` is told
/// as the pointer or the arrow keys move between them.
pub struct Menu<S: 'static> {
    key: String,
    at: At,
    align: Align,
    gap: f32,
    width: Width,
    min_width: f32,
    max_width: Option<f32>,
    max_height: Option<f32>,
    head: bool,
    across: bool,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<OnSub<S>>,
    modal: bool,
    returns: bool,
    returns_to: Option<String>,
    first: Option<String>,
    rested: bool,
    over_field: bool,
    on_hover: Option<Hover<S>>,
}

pub(crate) const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};
const MIN_WIDTH: f32 = 128.0;
const SUB_MIN_WIDTH: f32 = 96.0;
/// Between a row's parts.
const GAP: f32 = 6.0;
/// Between the labels in the path to an open submenu.
const PATH: char = '\n';

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>, at: At, entries: Vec<Entry<S>>) -> Menu<S> {
        Menu {
            key: key.into(),
            at,
            align: Align::Start,
            gap: 4.0,
            width: Width::Trigger,
            min_width: MIN_WIDTH,
            max_width: None,
            max_height: None,
            head: false,
            across: false,
            font: TEXT,
            entries,
            sub: None,
            on_sub: None,
            modal: true,
            returns: true,
            returns_to: None,
            first: None,
            rested: false,
            over_field: false,
            on_hover: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Width::Exact(width);
        self
    }

    /// As wide as its rows, not its trigger: `w-auto`.
    pub fn auto_width(mut self) -> Self {
        self.width = Width::Rows;
        self
    }

    /// As wide as its first entry, which can't be cut: the others are fitted to it.
    pub fn head_width(mut self) -> Self {
        self.head = true;
        self.auto_width()
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Scrolls past this height, where the window has room for more.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = Some(height);
        self
    }

    /// Which edge of the trigger it lines up with.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// How far off the trigger it stands, where that isn't 4.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Lines its far edge up with the trigger's, for one at the end of a row.
    pub fn align_end(mut self) -> Self {
        self.align = Align::End;
        self
    }

    /// Rows at the interface's 13px, as the sidebar's menus write `text-ui`.
    pub fn ui_text(mut self) -> Self {
        self.font = type_::UI;
        self
    }

    /// Its entries side by side, 2 apart. Up and Down still go from one to the next.
    pub fn across(mut self) -> Self {
        self.across = true;
        self
    }

    /// `false` lets a press outside it both close it and land on what it hit.
    pub fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    /// Gives its trigger no focus as it closes, as a prevented `onCloseAutoFocus`
    /// does. A pick that puts it somewhere itself still can.
    pub fn no_focus_return(mut self) -> Self {
        self.returns = false;
        self
    }

    /// What takes focus back as it closes, where that isn't what it hangs off.
    pub fn returns_to(mut self, key: impl Into<String>) -> Self {
        self.returns_to = Some(key.into());
        self
    }

    /// What takes focus as a modal menu opens, by the mouse as by the keys: its search.
    pub fn first(mut self, key: impl Into<String>) -> Self {
        self.first = Some(key.into());
        self
    }

    /// Opened by resting on its trigger, so it takes no focus and blocks nothing.
    pub fn rested(mut self, rested: bool) -> Self {
        self.rested = rested;
        self
    }

    /// Over a text field, which keeps the focus and its selection while a row is
    /// pressed. The caller shuts it, and lights the row the keys are on.
    pub fn over_field(mut self) -> Self {
        self.over_field = true;
        self.rested(true)
    }

    /// Hears the pointer come onto the menu and leave it.
    pub fn on_hover(mut self, on_hover: impl Fn(&mut S, bool, &mut Tx) + 'static) -> Self {
        self.on_hover = Some(Rc::new(on_hover));
        self
    }

    /// Which submenu is open, by its row's label, and what to tell when that
    /// changes. One inside another is their labels with a newline between.
    pub fn submenus(mut self, open: Option<String>, on_sub: impl Fn(&mut S, Option<String>) + 'static) -> Self {
        self.sub = open;
        self.on_sub = Some(Rc::new(on_sub));
        self
    }

    pub fn build(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + 'static) {
        let close: Act<S> = Rc::new(close);
        let context = matches!(self.at, At::Point(..));
        let rows = Rows {
            look,
            font: self.font,
            // `context-menu.tsx` draws its icons a step down and its submenus wider.
            icon: if context { 14.0 } else { 16.0 },
            sub_min: if context { MIN_WIDTH } else { SUB_MIN_WIDTH },
            close: close.clone(),
            on_sub: self.on_sub,
            rested: self.rested,
            over_field: self.over_field,
            search: self.first.clone(),
        };
        let trigger = match &self.at {
            At::Key(anchor, _) => rune::memo::layout_with(anchor, |r| r[2]),
            At::Point(..) => None,
        };
        let size = Size {
            width: match self.width {
                Width::Exact(width) => Some(width),
                Width::Trigger => trigger,
                Width::Rows => None,
            },
            min: Some(self.min_width),
            max: self.max_width,
            max_height: self.max_height,
            head: self.head,
            across: self.across,
        };
        let level = Level {
            key: self.key.clone(),
            path: None,
            parent: None,
        };
        let first = first_item(&self.entries).map(|i| format!("{}/{i}", self.key));
        let search = self.first;
        let surface = rows.surface(&level, self.entries, size, self.sub.as_deref(), &SHADOW_MD);

        let blurred = close.clone();
        on_blur::<S>().borrow_mut().push(blurred);
        let surface = match self.on_hover {
            Some(on_hover) => surface.on_hover_change(move |s: &mut S, on: bool, tx: &mut Tx| on_hover(s, on, tx)),
            None => surface,
        };
        let surface = if self.rested {
            surface.on_escape(move |s: &mut S, tx: &mut Tx| close(s, tx))
        } else if self.modal {
            layer.push(
                el().key(format!("{}/scrim", self.key))
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden(),
            );
            // One modal around the menu and its submenus, or a press in one counts
            // as outside and closes them all.
            // `web_focus` puts the focus on the menu itself, however it was opened.
            surface
                .on_mount(
                    move |_: &mut S, tx: &mut Tx| match (&search, first.clone().filter(|_| tx.focus_visible())) {
                        (Some(search), _) => tx.focus(search.clone(), tx.focus_visible()),
                        (None, Some(first)) => tx.focus(first, true),
                        (None, None) => tx.live_only(),
                    },
                )
                .modal_tx(true, move |s: &mut S, tx: &mut Tx| close(s, tx))
        } else {
            let trigger = match &self.at {
                At::Key(anchor, _) => anchor.clone(),
                At::Point(..) => String::new(),
            };
            passing(surface, &self.key, first, trigger, close)
        };
        let returns = self.returns;
        layer.push(match self.at {
            At::Key(anchor, side) => {
                let surface = if returns {
                    surface.focus_return(self.returns_to.as_ref().unwrap_or(&anchor))
                } else {
                    // Closing hands focus back to what had it before all the same.
                    let trigger = anchor.clone();
                    surface.on_unmount(move |_: &mut S, tx: &mut Tx| {
                        if tx.focused() == Some(trigger.as_str()) {
                            tx.blur();
                        }
                    })
                };
                float(surface, side, self.align, |e| {
                    e.anchored_fit(anchor, side, self.align, self.gap)
                })
            }
            // Beside the pointer rather than under it, so letting go of the
            // button lands on no row.
            At::Point(x, y) => float(surface, Side::Right, Align::Start, |e| {
                e.anchored_rect_fit([x, y, 0.0, 0.0], Side::Right, Align::Start, 2.0)
            }),
        });
    }
}

/// What closes the menus being drawn.
fn on_blur<S: 'static>() -> Rc<RefCell<Vec<Act<S>>>> {
    rune::runtime_slot(Vec::new, None)
}

/// Closes whatever menus this view drew once the window loses focus. For the
/// window's outermost element, the one thing told of that, whose own handler is
/// `also`.
pub fn menus_close_on_blur<S: 'static>(root: El, also: impl Fn(&mut S, bool, &mut Tx) + 'static) -> El {
    let menus = on_blur::<S>().take();
    root.on_window_focus(move |s: &mut S, focused, tx: &mut Tx| {
        if !focused {
            menus.iter().for_each(|close| close(s, tx));
        }
        also(s, focused, tx);
    })
}

/// A frame keyed `key` over a window that still answers: it takes focus as it
/// comes up, or gives it to `first` where the keyboard opened it, and closes on Escape or on a press outside it, which lands on what
/// it hit. The trigger closes it itself.
pub(crate) fn passing<S: 'static>(surface: El, key: &str, first: Option<String>, trigger: String, close: Act<S>) -> El {
    let (own, inside, escape) = (key.to_owned(), key.to_owned(), close.clone());
    surface
        .on_mount(move |_: &mut S, tx: &mut Tx| {
            let ring = tx.focus_visible();
            tx.focus(first.clone().filter(|_| ring).unwrap_or_else(|| own.clone()), ring);
        })
        .on_escape(move |s: &mut S, tx: &mut Tx| escape(s, tx))
        .on_any_press(move |s: &mut S, _, _, tx: &mut Tx| {
            if tx.is_hovered(&inside) || tx.is_hovered(&trigger) {
                return tx.live_only();
            }
            close(s, tx);
        })
}

/// Wires a menu's trigger: `open` runs as the button goes down, and on the keys
/// a menu button answers, Down among them.
pub fn menu_trigger<S: 'static>(e: El, open: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    let open: Act<S> = Rc::new(open);
    let by_key = open.clone();
    e.has_popup(HasPopup::Menu)
        .on_press(move |s: &mut S, tx: &mut Tx| open(s, tx))
        .press_on_down()
        .press_on_return()
        .on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
            let down = ev.key == Key::Down;
            if down {
                by_key(s, tx);
            }
            down
        })
}

/// Places a frame, and brings it in from the side it hangs off: 100ms of fade,
/// a 95% zoom and an 8px slide, and out by the first two.
pub(crate) fn float(surface: El, side: Side, align: Align, place: impl FnOnce(El) -> El) -> El {
    let along = match align {
        Align::Start => 0.0,
        Align::End => 1.0,
        _ => 0.5,
    };
    let (origin, from) = match side {
        Side::Top => (Vec2::new(along, 1.0), [0.0, 8.0]),
        Side::Left => (Vec2::new(1.0, along), [8.0, 0.0]),
        Side::Right => (Vec2::new(0.0, along), [-8.0, 0.0]),
        _ => (Vec2::new(along, 0.0), [0.0, -8.0]),
    };
    let zoom = Transition::scale_anchor(0.95, origin);
    let (enter, exit) = (Curve::tween(0.1, Easing::EASE), Curve::tween(0.1, Easing::EASE));
    crate::moves(place(surface))
        .anchored_margin(0.0)
        .anchored_flip_align(false)
        .transition(Transition::asymmetric(
            zoom.combined(Transition::offset(from[0], from[1])),
            zoom,
        ))
        .transition_motion(enter, exit)
}

/// The hairline a floating frame wears outside its edge: `ring-1 ring-foreground/10`.
pub(crate) fn ring(look: &Look) -> Shadow {
    Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: fade(look.c.foreground, 0.1),
        inset: false,
    }
}

#[derive(Clone, Copy, Default)]
struct Size {
    width: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    max_height: Option<f32>,
    /// The first entry alone settles the width.
    head: bool,
    across: bool,
}

/// One menu of the stack: the first, or one hanging off a row of the last.
struct Level {
    key: String,
    /// The labels that lead here. `None` for the menu itself.
    path: Option<String>,
    parent: Option<String>,
}

impl Level {
    fn to(&self, label: &str) -> String {
        match &self.path {
            Some(path) => format!("{path}{PATH}{label}"),
            None => label.to_owned(),
        }
    }

    /// Which of this menu's rows has its submenu open.
    fn open_row<'a>(&self, open: Option<&'a str>) -> Option<&'a str> {
        let rest = match &self.path {
            Some(path) => open?.strip_prefix(path.as_str())?.strip_prefix(PATH)?,
            None => open?,
        };
        rest.split(PATH).next()
    }
}

/// How long the pointer rests on a row before its submenu opens.
const HOVER: Duration = Duration::from_millis(100);
/// How long a pointer on its way to an open submenu may cross other rows.
const GRACE: Duration = Duration::from_millis(300);

/// Where the pointer is heading, which outlives any one drawing of a menu.
struct Aim {
    tracker: headless::MenuAimTracker,
    /// The row the pointer came onto, and when.
    entered: Option<(String, f64)>,
}

impl Default for Aim {
    fn default() -> Self {
        let config = headless::MenuAimConfig::new().rest_timeout(GRACE).max_stall(GRACE);
        Aim {
            tracker: headless::MenuAimTracker::with_config(config),
            entered: None,
        }
    }
}

fn aim() -> Rc<RefCell<Aim>> {
    rune::runtime_slot(Aim::default, None)
}

struct Rows<'a, S: 'static> {
    look: &'a Look,
    font: TextStyle,
    icon: f32,
    sub_min: f32,
    close: Act<S>,
    on_sub: Option<OnSub<S>>,
    rested: bool,
    over_field: bool,
    /// Its search holds the focus, which Rune lets no hovered row take.
    search: Option<String>,
}

impl<S: 'static> Rows<'_, S> {
    /// One menu's frame, holding the submenu open off one of its rows.
    fn surface(&self, level: &Level, entries: Vec<Entry<S>>, size: Size, open: Option<&str>, shadow: &[Shadow]) -> El {
        let c = &self.look.c;
        let key = &level.key;
        let open_row = level.open_row(open);
        let open_sub = entries.iter().enumerate().find_map(|(i, entry)| match entry {
            Entry::Item(item) if !item.sub.is_empty() && open_row == Some(item.name()) => {
                Some(format!("{key}/{i}/sub"))
            }
            _ => None,
        });

        let rows = if size.across { row().gap(2.0) } else { col() };
        let mut list = rows
            .w_full()
            .padding(4.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(4.0)
            .shrink()
            .min_h(0.0);
        let ends = first_item(&entries)
            .zip(entries.iter().rposition(takes_focus))
            .map(|(first, last)| Ends {
                first: format!("{key}/{first}"),
                last: format!("{key}/{last}"),
            });
        let mut sub = None;
        // Hovering a trigger leaves focus on it, and its list's digits work from there.
        let open_list = entries.iter().find_map(|entry| match entry {
            Entry::Item(item) if open_row == Some(item.name()) => Some(&item.sub),
            _ => None,
        });
        let digits: Vec<_> = entries
            .iter()
            .chain(open_list.into_iter().flatten())
            .filter_map(by_digit)
            .collect();
        for (i, entry) in entries.into_iter().enumerate() {
            let e = match entry {
                Entry::Separator => el().h(1.0).mx(-4.0).my(4.0).fill(c.border).role("separator"),
                Entry::Label(label) => row()
                    .px(6.0)
                    .py(4.0)
                    .child(text(label).font(type_::medium(type_::XS)).color(c.muted_foreground)),
                Entry::El(e) => e,
                Entry::Confirm(question, answers) => self.confirm(&format!("{key}/{i}"), question, answers),
                Entry::Item(mut item) => {
                    let row_key = format!("{key}/{i}");
                    let entries = std::mem::take(&mut item.sub);
                    let has_sub = !entries.is_empty();
                    item.wrap = size.width.is_some();
                    let is_open = has_sub && open_row == Some(item.name());
                    let first = first_item(&entries);
                    if is_open {
                        sub = Some(self.submenu(level, &row_key, &item, entries, open));
                    }
                    let e = self.row(
                        level,
                        row_key.clone(),
                        item,
                        first.filter(|_| has_sub),
                        has_sub,
                        open_sub.as_deref(),
                        is_open,
                    );
                    match &ends {
                        Some(ends) => ends.hold::<S>(e, row_key),
                        None => e,
                    }
                }
            };
            list = list.child(match size.head && i > 0 {
                // A basis of nothing asks for no width of its own.
                true => row().w_full().child(e.w(0.0).grow(1.0).min_w(0.0)),
                false => e,
            });
        }

        let min = size.min.unwrap_or_default();
        let mut frame = col()
            .key(key.clone())
            .role("menu")
            .focus_group()
            // Under `web_focus` an opening menu holds the focus itself, and only
            // something focusable hears the arrows.
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .min_w(min)
            .radius(radius::LG);
        if let Some(width) = size.width {
            frame = frame.w(width.max(min));
        }
        if let Some(max) = size.max {
            frame = frame.max_w(max);
        }
        if let Some(max) = size.max_height {
            frame = frame.max_h(max);
        }
        let frame = shadows(
            popover_surface(self.look, frame),
            std::iter::once(ring(self.look)).chain(shadow.iter().copied()),
        );
        let frame = self.pick_by_digit(frame, digits);
        let list = self.look.scroll_box(format!("{key}/list"), list);
        self.watch(frame, level, open_sub)
            .preserve_focus_on_press(self.over_field)
            .child(list)
            .children(sub)
    }

    fn pick_by_digit(&self, frame: El, digits: Vec<(String, Act<S>)>) -> El {
        if digits.is_empty() {
            return frame;
        }
        let close = self.close.clone();
        frame.chain_on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
            let Key::Text(typed) = &ev.key else { return false };
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            let Some((_, act)) = digits.iter().find(|(digit, _)| digit == typed) else {
                return false;
            };
            close(s, tx);
            act(s, tx);
            true
        })
    }

    fn confirm(&self, key: &str, question: String, answers: [Item<S>; 2]) -> El {
        let c = &self.look.c;
        let answers = answers.into_iter().enumerate().map(|(n, item)| {
            let (ink, lit) = self.inks(item.danger);
            let rest = if item.danger {
                fade(c.destructive, 0.1)
            } else {
                Color::TRANSPARENT
            };
            let e = row()
                .px(6.0)
                .py(4.0)
                .justify_center()
                .radius(radius::MD)
                .fill(rest)
                .child(text(item.label.clone()).font(self.font).color(ink));
            let key = format!("{key}/{n}");
            let e = headless::MenuItem::new(&key, item.label.clone())
                .visual(e)
                .build_menu_item(key.clone(), false)
                .focus_highlight(lit);
            // The row that asked is gone, and with it the keyboard's place.
            let e = match n {
                0 => e.on_mount(move |_: &mut S, tx: &mut Tx| {
                    if tx.focus_visible() {
                        tx.focus(key.clone(), true);
                    }
                }),
                _ => e,
            };
            self.picks(e, item.act, item.keep_open).flex_basis(0.0).grow(1.0)
        });
        let question = text(question).font(self.font).color(c.muted_foreground);
        col()
            .child(row().px(6.0).py(4.0).child(question))
            .child(row().mt(4.0).gap(4.0).children(answers))
    }

    /// A row's ink, and its fill under the pointer or the keyboard.
    fn inks(&self, danger: bool) -> (Color, Color) {
        let c = &self.look.c;
        match danger {
            true => (
                c.destructive,
                fade(c.destructive, if self.look.dark { 0.2 } else { 0.1 }),
            ),
            false => (self.look.var("--popover-foreground"), self.look.var("--accent")),
        }
    }

    /// Runs `act` on a press, closing the menu first unless it is to stay.
    fn picks(&self, e: El, act: Option<Act<S>>, keep: bool) -> El {
        let close = self.close.clone();
        e.on_press(move |s: &mut S, tx: &mut Tx| {
            if !keep {
                close(s, tx);
            }
            if let Some(act) = &act {
                act(s, tx);
            }
        })
    }

    fn submenu(&self, level: &Level, row_key: &str, item: &Item<S>, entries: Vec<Entry<S>>, open: Option<&str>) -> El {
        let inner = Level {
            key: format!("{row_key}/sub"),
            path: Some(level.to(item.name())),
            parent: Some(level.key.clone()),
        };
        let size = Size {
            min: item.sub_size.min.or(Some(self.sub_min)),
            ..item.sub_size
        };
        let mut surface = self.surface(&inner, entries, size, open, &SHADOW_LG);
        if let Some(on_sub) = self.on_sub.clone() {
            let (back, row) = (level.path.clone(), row_key.to_owned());
            surface = surface.chain_on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.key != Key::Left {
                    return false;
                }
                tx.focus(row.clone(), true);
                on_sub(s, back.clone());
                true
            });
        }
        float(surface, Side::Right, Align::Start, |e| {
            e.anchored_fit(row_key, Side::Right, Align::Start, 0.0)
        })
    }

    /// Follows the pointer over one menu, so a slanted path to its open submenu
    /// isn't taken for picking the rows it crosses.
    fn watch(&self, frame: El, level: &Level, open_sub: Option<String>) -> El {
        if self.on_sub.is_none() {
            return frame;
        }
        let aim = aim();
        aim.borrow_mut()
            .tracker
            .sync_open_submenu(&level.key, open_sub.as_deref());
        let (rects, key) = (aim.clone(), level.key.clone());
        let (own, parent) = (level.key.clone(), level.parent.clone());
        frame
            .on_layout_any(move |rect, tx| {
                rects.borrow_mut().tracker.record_layout(&key, rect);
                tx.live_only();
            })
            .on_pointer_move_any(move |p, tx| {
                let at = [p.window_x, p.window_y];
                aim.borrow_mut()
                    .tracker
                    .record_pointer_move(&own, parent.as_deref(), at, tx.clock());
                tx.live_only();
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        level: &Level,
        key: String,
        item: Item<S>,
        first: Option<usize>,
        has_sub: bool,
        open_sub: Option<&str>,
        open: bool,
    ) -> El {
        let c = &self.look.c;
        let own = (has_sub && !item.disabled).then(|| level.to(item.name()));
        let (ink, lit) = self.inks(item.danger);
        let lit = item.tint.unwrap_or(lit);
        let lit_ink = self.look.var("--accent-foreground");
        // A row's words and marks, in their own ink until it is lit.
        let inked = |e: El, rest: Color| match item.danger || item.disabled {
            true => e.color(rest),
            false => e.color(if open { lit_ink } else { rest }).group_color(lit_ink),
        };
        let words = match (item.danger_ink, item.muted) {
            (true, _) => c.destructive,
            (_, true) => c.muted_foreground,
            _ => ink,
        };
        let glyph = if item.quiet_icon { c.muted_foreground } else { words };
        // `focus:**:text-accent-foreground`, which a destructive row leaves out.
        let quiet = |e: El| match item.danger {
            true => e.color(c.muted_foreground),
            false => e
                .color(c.muted_foreground)
                .group_color(self.look.var("--accent-foreground")),
        };
        let size = if has_sub { 16.0 } else { self.icon };
        let label = inked(text(item.label.clone()).font(self.font), words).shrink();
        let label = match (item.truncate, item.wrap) {
            (true, _) => label.truncate(),
            (_, true) => label.wrap(),
            _ => label,
        };
        let label = match item.max_label {
            Some(width) => label.max_w(width),
            None => label,
        };
        let faint = fade(c.muted_foreground, 0.6);
        let label = match item.aside {
            Some(aside) => {
                let aside = text(aside).font(self.font).color(faint).group_color(lit_ink);
                row()
                    .gap(4.0)
                    .shrink()
                    .min_w(0.0)
                    .child(label.min_w(0.0))
                    .child(aside.shrink_by(0.0))
            }
            None => label,
        };
        let front = row()
            .shrink()
            .min_w(0.0)
            .gap(GAP)
            .items_center()
            .children(item.lead)
            .children(item.icon.map(|i| inked(icon(i, size), glyph)))
            .child(label);
        let on = matches!(item.tick, Tick::Check(true) | Tick::Radio(true));
        let mut e = row().gap(GAP).items_center().child(front);
        let cap = |digit: u8| crate::keys::keycap(self.look, &digit.to_string(), lit_ink);
        // A row with a tick has its cap where the tick would be.
        let (cap, in_place) = match item.tick {
            Tick::None => (item.digit.map(cap), None),
            _ => (None, item.digit.filter(|_| !on).map(cap)),
        };
        if item.hint.is_some() || item.note.is_some() || cap.is_some() || item.trail.is_some() || has_sub {
            let mut end = row()
                .items_center()
                .gap(GAP)
                .children(item.hint.map(|hint| quiet(text(hint).font(type_::XS))))
                .children(item.note.map(|note| quiet(text(note).font(self.font)).shrink_by(0.0)))
                .children(cap)
                .children(item.trail);
            if has_sub {
                end = end.child(
                    item.mark
                        .unwrap_or_else(|| inked(icon(&lucide::CHEVRON_RIGHT, 16.0), ink)),
                );
            }
            e = e.justify_between().child(end);
        }
        if let Some(detail) = item.detail {
            if on {
                e = e.justify_between().child(inked(icon(&lucide::CHECK, 14.0), ink));
            }
            let detail = quiet(text(detail).font(type_::UI)).wrap();
            e = col().child(e.w_full()).child(detail).px(6.0);
        } else if item.tick == Tick::None {
            e = e.px(6.0);
        } else {
            e = e.pl(6.0).pr(32.0);
            let end = if on {
                Some(inked(icon(&lucide::CHECK, 16.0), ink))
            } else {
                in_place
            };
            e = e.children(end.map(|end| {
                col()
                    .pin(None, Some(0.0), Some(8.0), Some(0.0))
                    .justify_center()
                    .child(end)
            }));
        }
        // A drawn row brings its own padding.
        let e = item.drawn.map_or_else(|| e.py(4.0), |drawn| *drawn);
        let e = e
            .radius(item.corner)
            .hover_group()
            .fill(if open || item.lit { lit } else { Color::TRANSPARENT });

        let mut wired = headless::MenuItem::new(&key, item.label.clone())
            .disabled(item.disabled)
            .visual(e);
        wired = match item.tick {
            Tick::None => wired,
            Tick::Check(on) => wired.checked(on),
            Tick::Radio(on) => wired.radio(on),
        };
        if has_sub {
            wired = wired.expanded(open);
        }
        let mut e = wired.build_menu_item(key.clone(), false).focus_highlight(lit);
        if item.pointer {
            e = e.cursor(Cursor::Pointer);
        }
        if let Some(title) = item.title {
            e = crate::title(e, title);
        }
        if self.rested {
            // Rune lights no row while a text field holds the caret, as it may here.
            e = e.hover_fill(lit);
        }
        if self.over_field {
            e = e.focusable(false);
        }
        if let Some(search) = self.search.clone().filter(|_| !item.disabled) {
            e = pointed(e, level.key.clone(), key.clone(), search);
        }
        if let Some(on_sub) = &self.on_sub {
            e = hovered(e, level, &key, own.clone().filter(|_| !open), open_sub, on_sub.clone());
            if let Some(path) = own {
                let pick = item.act.map(|act| -> Act<S> {
                    let close = self.close.clone();
                    Rc::new(move |s, tx| {
                        close(s, tx);
                        act(s, tx);
                    })
                });
                return opens(e, format!("{key}/sub"), path, first, open, on_sub.clone(), pick);
            }
        }
        if item.disabled {
            return e.dim(0.5);
        }
        self.picks(e, item.act, item.keep_open)
    }
}

/// Takes the focus from the field `search` as the pointer moves over the
/// row, and leaves it with the menu as the pointer goes. Coming in is not
/// enough: a row that slides under a still pointer as the search narrows takes
/// nothing from the typing.
fn pointed(e: El, menu: String, row: String, search: String) -> El {
    let own = row.clone();
    e.on_pointer_move_any(move |_, tx| match tx.focused() == Some(row.as_str()) {
        true => tx.live_only(),
        false => tx.focus(row.clone(), true),
    })
    .on_hover_change_any(move |on, tx| {
        // The row left lets go before the next takes hold, and the last word wins.
        if on && !tx.focus_within(&search) {
            tx.focus(own.clone(), true);
        } else if !on && tx.focused() == Some(own.as_str()) {
            tx.focus(menu.clone(), false);
        } else {
            tx.live_only();
        }
    })
}

/// A numbered item's key and act, unless it is disabled.
fn by_digit<S>(entry: &Entry<S>) -> Option<(String, Act<S>)> {
    let Entry::Item(item) = entry else { return None };
    let digit = item.digit.filter(|_| !item.disabled)?;
    Some((digit.to_string(), item.act.clone()?))
}

fn takes_focus<S>(entry: &Entry<S>) -> bool {
    matches!(entry, Entry::Item(item) if !item.disabled)
}

fn first_item<S>(entries: &[Entry<S>]) -> Option<usize> {
    entries.iter().position(takes_focus)
}

/// The rows a menu's arrow keys stop at.
#[derive(Clone)]
struct Ends {
    first: String,
    last: String,
}

impl Ends {
    /// Radix's keys where Rune's differ: arrows stop at the ends, a page goes all
    /// the way, and Tab does nothing.
    fn hold<S: 'static>(&self, e: El, row: String) -> El {
        let ends = self.clone();
        e.chain_on_key(move |_: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
            // Before a row is lit the arrows light one, and Up lights the last.
            let lit = tx.focus_visible();
            let to = match ev.key {
                Key::Tab => None,
                Key::Up if lit && row == ends.first => None,
                Key::Down if lit && row == ends.last => None,
                Key::PageUp => Some(&ends.first),
                Key::PageDown => Some(&ends.last),
                _ => return false,
            };
            match to {
                Some(to) => tx.focus(to.clone(), true),
                None => tx.live_only(),
            }
            true
        })
    }
}

/// What the pointer coming onto a row does: shuts the submenu open off another,
/// and opens this row's own after a rest.
fn hovered<S: 'static>(
    e: El,
    level: &Level,
    row_key: &str,
    own: Option<String>,
    open_sub: Option<&str>,
    on_sub: OnSub<S>,
) -> El {
    let aim = aim();
    let (menu, row, back) = (level.key.clone(), row_key.to_owned(), level.path.clone());
    let other = open_sub
        .filter(|sub| sub.strip_suffix("/sub") != Some(row_key))
        .map(str::to_owned);
    let sub = open_sub.filter(|_| other.is_none()).map(str::to_owned);
    // A zero delay is none, and a row with none can't put its hover off.
    e.hover_delays(Duration::from_millis(1), Duration::ZERO)
        .on_hover_change(move |s: &mut S, on: bool, tx: &mut Tx| {
            let now = tx.clock();
            let mut aim = aim.borrow_mut();
            if !on {
                aim.entered = None;
                // Off the open one, and not on the way into what it opened.
                let left = sub
                    .as_ref()
                    .is_some_and(|sub| !tx.is_hovered(sub) && aim.tracker.remaining_grace(&menu, sub, now).is_none());
                drop(aim);
                return match left {
                    true => on_sub(s, back.clone()),
                    false => tx.live_only(),
                };
            }
            let rested = matches!(&aim.entered, Some((key, at))
                if *key == row && (0.09..0.5).contains(&(now - at)));
            if let Some(own) = own.as_ref().filter(|_| rested) {
                aim.entered = None;
                drop(aim);
                return on_sub(s, Some(own.clone()));
            }
            let grace = other
                .as_ref()
                .and_then(|other| aim.tracker.remaining_grace(&menu, other, now));
            if let Some(grace) = grace {
                tx.defer_hover_enter(grace);
                return tx.live_only();
            }
            if own.is_some() {
                aim.entered = Some((row.clone(), now));
                tx.defer_hover_enter(HOVER);
            }
            drop(aim);
            match other {
                Some(_) => on_sub(s, back.clone()),
                None => tx.live_only(),
            }
        })
}

/// A row that opens a submenu: a click leaves focus on it or does `pick`, a key goes inside.
fn opens<S: 'static>(
    e: El,
    sub: String,
    path: String,
    first: Option<usize>,
    open: bool,
    on_sub: OnSub<S>,
    pick: Option<Act<S>>,
) -> El {
    let into = first.map(|i| format!("{sub}/{i}"));
    let enter: Act<S> = Rc::new({
        let (path, on_sub) = (path.clone(), on_sub.clone());
        move |s, tx| {
            if let Some(first) = &into {
                tx.focus_when_shown(first.clone(), true);
            }
            on_sub(s, Some(path.clone()));
        }
    });
    let by_key = enter.clone();
    e.on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
        let right = ev.key == Key::Right;
        if right {
            by_key(s, tx);
        }
        right
    })
    .on_press(move |s: &mut S, tx: &mut Tx| {
        if tx.press_point().is_none() {
            enter(s, tx);
        } else if let Some(pick) = &pick {
            pick(s, tx);
        } else if open {
            tx.live_only();
        } else {
            on_sub(s, Some(path.clone()));
        }
    })
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
