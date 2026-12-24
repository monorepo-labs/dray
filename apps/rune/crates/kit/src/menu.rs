use std::rc::Rc;

use rune::{Align, Color, El, Icon, Key, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_MD, headless, popover_surface, shadows};

type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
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
pub enum Entry<S: 'static> {
    Item(Item<S>),
    Label(String),
    Separator,
}

pub struct Item<S: 'static> {
    label: String,
    detail: Option<String>,
    icon: Option<&'static Icon>,
    hint: Option<String>,
    checked: Option<bool>,
    danger: bool,
    disabled: bool,
    act: Option<Act<S>>,
    sub: Vec<Entry<S>>,
    keep_open: bool,
    title: Option<String>,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Item<S> {
        Item {
            label: label.into(),
            detail: None,
            icon: None,
            hint: None,
            checked: None,
            danger: false,
            disabled: false,
            act: None,
            sub: Vec::new(),
            keep_open: false,
            title: None,
        }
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

    /// What picking it does, on lines of its own under the label.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The shortcut, or any quiet word at the row's end.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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

    pub fn submenu(mut self, entries: Vec<Entry<S>>) -> Self {
        self.sub = entries;
        self
    }
}

impl<S: 'static> From<Item<S>> for Entry<S> {
    fn from(item: Item<S>) -> Self {
        Entry::Item(item)
    }
}

/// `dropdown-menu.tsx` and `context-menu.tsx`, which draw alike.
///
/// The caller holds whether it is open, and which submenu is; `on_sub` is told
/// as the pointer or the arrow keys move between them.
pub struct Menu<S: 'static> {
    key: String,
    at: At,
    width: Option<f32>,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
    align: Align,
    footer: Option<El>,
    on_hover: Option<Hover<S>>,
    rested: bool,
}

/// Seconds before a row's `title` shows, about a browser's own.
const TITLE_DELAY: f64 = 0.7;

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>, at: At, entries: Vec<Entry<S>>) -> Menu<S> {
        Menu {
            key: key.into(),
            at,
            width: None,
            font: TEXT,
            entries,
            sub: None,
            on_sub: None,
            align: Align::Start,
            footer: None,
            on_hover: None,
            rested: false,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Which edge of its trigger the menu lines up with.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Drawn under a line of its own, after the last row.
    pub fn footer(mut self, footer: El) -> Self {
        self.footer = Some(footer);
        self
    }

    /// Opened by resting on its trigger, so it takes no focus and blocks nothing.
    pub fn rested(mut self, rested: bool) -> Self {
        self.rested = rested;
        self
    }

    /// Hears the pointer come onto the menu and leave it.
    pub fn on_hover(mut self, on_hover: impl Fn(&mut S, bool, &mut Tx) + 'static) -> Self {
        self.on_hover = Some(Rc::new(on_hover));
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

    pub fn submenus(mut self, open: Option<String>, on_sub: impl Fn(&mut S, Option<String>) + 'static) -> Self {
        self.sub = open;
        self.on_sub = Some(Rc::new(on_sub));
        self
    }

    pub fn build(self, look: &Look, layer: &mut Layer, close: impl Fn(&mut S, &mut Tx) + 'static) {
        let close: Act<S> = Rc::new(close);
        let rows = Rows {
            look,
            font: self.font,
            close: close.clone(),
            on_sub: self.on_sub,
            rested: self.rested,
        };
        let (surface, sub) = rows.surface(&self.key, self.entries, self.width, self.footer, self.sub.as_deref());

        let dismiss = close.clone();
        let surface = match self.on_hover {
            Some(on_hover) => surface.on_hover_change(move |s: &mut S, on: bool, tx: &mut Tx| on_hover(s, on, tx)),
            None => surface,
        };
        let surface = if self.rested {
            surface.on_escape(move |s: &mut S, tx: &mut Tx| dismiss(s, tx))
        } else {
            layer.push(
                el().key(format!("{}/scrim", self.key))
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .a11y_hidden(),
            );
            // One modal around the menu and its submenu, or a press in the submenu
            // counts as outside and closes both.
            surface.modal_tx(true, move |s: &mut S, tx: &mut Tx| dismiss(s, tx))
        };
        let surface = match self.at {
            At::Key(anchor, side) => surface
                .focus_return(&anchor)
                .anchored_fit(anchor, side, self.align, 4.0),
            At::Point(x, y) => surface.anchored_rect_fit([x, y, 0.0, 0.0], Side::Bottom, rune::Align::Start, 0.0),
        };
        layer.push(surface.children(sub));
    }
}

struct Rows<'a, S: 'static> {
    look: &'a Look,
    font: TextStyle,
    close: Act<S>,
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
    rested: bool,
}

impl<S: 'static> Rows<'_, S> {
    /// The menu, and the submenu open off one of its rows.
    fn surface(
        &self,
        key: &str,
        entries: Vec<Entry<S>>,
        width: Option<f32>,
        footer: Option<El>,
        open: Option<&str>,
    ) -> (El, Option<El>) {
        let c = &self.look.c;
        let mut list = col()
            .key(key)
            .role("menu")
            .focus_group()
            .min_w(width.unwrap_or(128.0))
            .padding(4.0)
            // A long one is held to the window by its anchor, and scrolls.
            .scroll(ScrollSpec::default());
        if let Some(width) = width {
            list = list.w(width);
        }
        let mut sub = None;
        let separator = || {
            el().h(1.0)
                .ml(-4.0)
                .mr(-4.0)
                .mt(4.0)
                .mb(4.0)
                .fill(c.border)
                .role("separator")
        };
        for (i, entry) in entries.into_iter().enumerate() {
            list = list.child(match entry {
                Entry::Separator => separator(),
                Entry::Label(label) => row()
                    .px(6.0)
                    .py(4.0)
                    .child(text(label).font(type_::medium(type_::XS)).color(c.muted_foreground)),
                Entry::Item(mut item) => {
                    let row_key = format!("{key}/{i}");
                    let entries = std::mem::take(&mut item.sub);
                    let has_sub = !entries.is_empty();
                    let is_open = has_sub && open == Some(item.label.as_str());
                    if is_open {
                        let (surface, _) = self.surface(&format!("{row_key}/sub"), entries, None, None, None);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, rune::Align::Start, 0.0));
                    }
                    self.row(row_key, item, has_sub, is_open)
                }
            });
        }
        if let Some(footer) = footer {
            list = list.child(separator()).child(footer);
        }
        let surface = shadows(popover_surface(self.look, list), SHADOW_MD)
            .radius(radius::LG)
            .border(1.0, fade(c.foreground, 0.1))
            .transition(Transition::opacity());
        (surface, sub)
    }

    fn row(&self, key: String, item: Item<S>, has_sub: bool, open: bool) -> El {
        let c = &self.look.c;
        let ink = if item.danger {
            c.destructive
        } else {
            self.look.var("--popover-foreground")
        };
        let lit = match item.danger {
            true => fade(c.destructive, if self.look.dark { 0.2 } else { 0.1 }),
            false => self.look.var("--accent"),
        };
        let rest = if open { lit } else { Color::TRANSPARENT };
        // `dropdown-menu.tsx`'s radio row keeps room for its tick, picked or not.
        // One with a detail is a plain row that draws its own.
        let radio = item.checked.is_some() && item.detail.is_none();
        let mut e = row()
            .gap(6.0)
            .items_center()
            .children(item.icon.map(|i| icon(i, 16.0).color(ink)))
            .child(text(item.label.clone()).font(self.font).color(ink).truncate())
            .child(crate::grow());
        if let Some(hint) = item.hint {
            e = e.child(text(hint).font(type_::XS).color(c.muted_foreground));
        }
        if item.checked == Some(true) {
            e = match radio {
                true => {
                    let top = (self.font.line_height + 8.0 - 16.0) / 2.0;
                    e.child(
                        icon(&lucide::CHECK, 16.0)
                            .color(ink)
                            .pin(None, Some(top), Some(8.0), None),
                    )
                }
                false => e.child(icon(&lucide::CHECK, 14.0).color(ink)),
            };
        }
        if has_sub {
            e = e.child(icon(&lucide::CHEVRON_RIGHT, 16.0).color(ink));
        }
        if let Some(detail) = item.detail {
            let detail = text(detail)
                .font(type_::UI)
                .color(c.muted_foreground)
                .group_color(self.look.var("--accent-foreground"))
                .wrap();
            e = col().hover_group().child(e).child(detail);
        }
        let e = e
            .pl(6.0)
            .pr(if radio { 32.0 } else { 6.0 })
            .py(4.0)
            .radius(radius::MD)
            .fill(rest);
        let mut wired = headless::MenuItem::new(&key, item.label.clone())
            .disabled(item.disabled)
            .visual(e);
        if let Some(on) = item.checked {
            wired = wired.radio(on);
        }
        if has_sub {
            wired = wired.expanded(open);
        }
        let mut e = wired
            .build_menu_item(key, item.checked == Some(true))
            .focus_highlight(lit);
        if let Some(title) = item.title {
            e = e.help(title).help_delay(TITLE_DELAY);
        }
        if self.rested {
            // Rune lights no row while a text field holds the caret, as it may here.
            e = e.hover_fill(lit);
        }
        if item.disabled {
            return e.dim(0.5);
        }
        if let Some(on_sub) = self.on_sub.clone() {
            let name = has_sub.then(|| item.label.clone());
            let (hover, keys) = (on_sub.clone(), name.clone());
            e = e.on_hover_change(move |s: &mut S, on: bool, _: &mut Tx| {
                if on {
                    hover(s, name.clone());
                }
            });
            e = e.on_key(move |s: &mut S, key: &rune::KeyEvent, _: &mut Tx| match key.key {
                Key::Right if keys.is_some() => {
                    on_sub(s, keys.clone());
                    true
                }
                Key::Left => {
                    on_sub(s, None);
                    true
                }
                _ => false,
            });
        }
        if has_sub {
            return e;
        }
        let (close, act, keep) = (self.close.clone(), item.act, item.keep_open);
        e.on_press(move |s: &mut S, tx: &mut Tx| {
            if !keep {
                close(s, tx);
            }
            if let Some(act) = &act {
                act(s, tx);
            }
        })
    }
}
