use std::rc::Rc;

use rune::{Color, El, Icon, Key, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_MD, headless, popover_surface, shadows};

type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

/// Where a menu opens from.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    /// Under the element with this key, or beside it.
    Key(String, Side),
    /// At the pointer, for a right-click.
    Point(f32, f32),
}

/// Told which row's submenu is open.
type OnSub<S> = Rc<dyn Fn(&mut S, Option<String>)>;

/// One line of a menu.
// Nearly every entry is an item, so a box would save nothing.
#[allow(clippy::large_enum_variant)]
pub enum Entry<S: 'static> {
    Item(Item<S>),
    Label(String),
    /// A label at the rows' own size and weight, where React writes `text-ui font-normal` on it.
    Quiet(String),
    Separator,
}

pub struct Item<S: 'static> {
    label: String,
    icon: Option<&'static Icon>,
    hint: Option<String>,
    checked: Option<bool>,
    danger: bool,
    disabled: bool,
    act: Option<Act<S>>,
    sub: Vec<Entry<S>>,
    sub_width: Option<f32>,
    keep_open: bool,
    content: Option<El>,
    tight: bool,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Item<S> {
        Item {
            label: label.into(),
            icon: None,
            hint: None,
            checked: None,
            danger: false,
            disabled: false,
            act: None,
            sub: Vec::new(),
            sub_width: None,
            keep_open: false,
            content: None,
            tight: false,
        }
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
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

    /// With [`Item::on_select`] too, hovering opens it and a press picks the row itself.
    pub fn submenu(mut self, entries: Vec<Entry<S>>) -> Self {
        self.sub = entries;
        self
    }

    /// The submenu's least width, where the caller writes `min-w-*` on it.
    pub fn submenu_width(mut self, width: f32) -> Self {
        self.sub_width = Some(width);
        self
    }

    /// Drawn in place of the icon, label and hint, for a row that is more than
    /// those. The label still names it to a screen reader.
    pub fn content(mut self, content: El) -> Self {
        self.content = Some(content);
        self
    }

    /// Only the picked row keeps room for its check; the rest end at the menu's edge.
    pub fn tight(mut self) -> Self {
        self.tight = true;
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
    size: Bounds,
    head: Option<El>,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<OnSub<S>>,
}

/// A menu's own size. Unset, it is as wide as its rows and as tall as fits.
#[derive(Clone, Copy, Default)]
struct Bounds {
    width: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    height: Option<f32>,
}

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>, at: At, entries: Vec<Entry<S>>) -> Menu<S> {
        Menu {
            key: key.into(),
            at,
            size: Bounds::default(),
            head: None,
            font: TEXT,
            entries,
            sub: None,
            on_sub: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.size.width = Some(width);
        self
    }

    /// As wide as its rows, and no narrower than this.
    pub fn width_from(mut self, min: f32) -> Self {
        self.size.min = Some(min);
        self
    }

    /// As wide as its rows between these two.
    pub fn width_between(mut self, min: f32, max: f32) -> Self {
        self.size.min = Some(min);
        self.size.max = Some(max);
        self
    }

    /// Scrolls past this height, where the window has more.
    pub fn max_height(mut self, height: f32) -> Self {
        self.size.height = Some(height);
        self
    }

    /// Something above the rows that scrolls with them: a filter field.
    pub fn head(mut self, head: El) -> Self {
        self.head = Some(head);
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
        };
        let (surface, sub) = rows.surface(
            &self.key,
            self.head,
            self.entries,
            self.size,
            self.sub.as_deref(),
            false,
        );

        layer.push(
            el().key(format!("{}/scrim", self.key))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden(),
        );
        // One modal around the menu and its submenu, or a press in the submenu
        // counts as outside and closes both.
        let dismiss = close.clone();
        let surface = surface.modal_tx(true, move |s: &mut S, tx: &mut Tx| dismiss(s, tx));
        let surface = match self.at {
            At::Key(anchor, side) => surface
                .focus_return(&anchor)
                .anchored_fit(anchor, side, rune::Align::Start, 4.0),
            At::Point(x, y) => surface.anchored_rect_fit([x, y, 0.0, 0.0], Side::Bottom, rune::Align::Start, 0.0),
        };
        layer.push(surface.children(sub));
    }
}

struct Rows<'a, S: 'static> {
    look: &'a Look,
    font: TextStyle,
    close: Act<S>,
    on_sub: Option<OnSub<S>>,
}

impl<S: 'static> Rows<'_, S> {
    /// The menu, and the submenu open off one of its rows.
    fn surface(
        &self,
        key: &str,
        head: Option<El>,
        entries: Vec<Entry<S>>,
        size: Bounds,
        open: Option<&str>,
        nested: bool,
    ) -> (El, Option<El>) {
        let c = &self.look.c;
        let mut menu = col()
            .key(key)
            .role("menu")
            .focus_group()
            .min_w(size.width.or(size.min).unwrap_or(128.0));
        if let Some(width) = size.width {
            menu = menu.w(width);
        }
        if let Some(max) = size.max {
            menu = menu.max_w(max);
        }
        if let Some(height) = size.height {
            menu = menu.max_h(height);
        }
        // Scrolls past what the window leaves it, as Radix caps one. Inside the
        // surface, which a submenu hangs off and would be clipped by.
        let mut list = col()
            .padding(4.0)
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .children(head);
        let mut sub = None;
        for (i, entry) in entries.into_iter().enumerate() {
            list = list.child(match entry {
                Entry::Separator => el()
                    .h(1.0)
                    .ml(-4.0)
                    .mr(-4.0)
                    .mt(4.0)
                    .mb(4.0)
                    .fill(c.border)
                    .role("separator"),
                Entry::Label(label) => row()
                    .px(6.0)
                    .py(4.0)
                    .child(text(label).font(type_::medium(type_::XS)).color(c.muted_foreground)),
                Entry::Quiet(label) => row()
                    .px(6.0)
                    .py(4.0)
                    .child(text(label).font(self.font).color(c.muted_foreground)),
                Entry::Item(mut item) => {
                    let row_key = format!("{key}/{i}");
                    let entries = std::mem::take(&mut item.sub);
                    let size = Bounds {
                        min: Some(item.sub_width.unwrap_or(128.0)),
                        ..Bounds::default()
                    };
                    let has_sub = !entries.is_empty();
                    let usable = |e: &Entry<S>| matches!(e, Entry::Item(item) if !item.disabled);
                    let first_sub = entries.iter().position(usable).unwrap_or(0);
                    let is_open = has_sub && open == Some(item.label.as_str());
                    if is_open {
                        let (surface, _) = self.surface(&format!("{row_key}/sub"), None, entries, size, None, true);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, rune::Align::Start, 0.0));
                    }
                    self.row(row_key, item, has_sub, first_sub, is_open, nested)
                }
            });
        }
        let surface = shadows(popover_surface(self.look, menu.child(list)), SHADOW_MD)
            .radius(radius::LG)
            .border(1.0, fade(c.foreground, 0.1))
            .transition(Transition::opacity());
        (surface, sub)
    }

    fn row(&self, key: String, item: Item<S>, has_sub: bool, first_sub: usize, open: bool, nested: bool) -> El {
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
        // The highlighted row's ink, for everything in it but a danger row's.
        let over = if item.danger {
            ink
        } else {
            self.look.var("--accent-foreground")
        };
        let picked = item.checked == Some(true);
        let own = item.content.is_some();
        let mut e = match item.content {
            // Stretched by a column, since `grow` would leave its width out of the menu's.
            Some(content) => col().child(content),
            None => row()
                .items_center()
                .gap(6.0)
                .children(item.icon.map(|i| icon(i, 16.0).color(ink).group_color(over)))
                .child(
                    text(item.label.clone())
                        .font(self.font)
                        .color(ink)
                        .group_color(over)
                        .truncate(),
                )
                .child(crate::grow())
                .children(
                    item.hint
                        .map(|h| text(h).font(type_::XS).color(c.muted_foreground).group_color(over)),
                ),
        }
        .px(6.0)
        .py(4.0)
        .radius(radius::MD)
        .fill(if open { lit } else { Color::TRANSPARENT });
        if !item.disabled {
            e = e.hover_group();
        }
        if has_sub {
            // A picked row wears its check in place of the chevron.
            let (glyph, size) = if picked {
                (&lucide::CHECK, 14.0)
            } else {
                (&lucide::CHEVRON_RIGHT, 16.0)
            };
            let mark = icon(glyph, size).color(ink).group_color(over);
            e = if own {
                let mark = row().items_center().child(mark);
                e.pr(12.0 + size).child(mark.pin(None, Some(0.0), Some(6.0), Some(0.0)))
            } else {
                e.child(mark)
            };
        } else if item.checked.is_some() {
            e = e.pr(if item.tight && !picked { 8.0 } else { 32.0 });
            if picked {
                let check = row()
                    .items_center()
                    .child(icon(&lucide::CHECK, 16.0).color(ink).group_color(over));
                e = e.child(check.pin(None, Some(0.0), Some(8.0), Some(0.0)));
            }
        }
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
            .build_menu_item(key.clone(), item.checked == Some(true))
            .focus_highlight(lit);
        if item.disabled {
            return e.dim(0.5);
        }
        if let Some(on_sub) = self.on_sub.clone() {
            let name = has_sub.then(|| item.label.clone());
            let (hover, keys) = (on_sub.clone(), name.clone());
            e = e.on_hover_change(move |s: &mut S, on: bool, _: &mut Tx| {
                // A submenu's own rows have none to name, and naming none closes it.
                if on && !nested {
                    hover(s, name.clone());
                }
            });
            let first = format!("{key}/sub/{first_sub}");
            let trigger = nested
                .then(|| key.rsplit_once("/sub/").map(|(row, _)| row.to_string()))
                .flatten();
            e = e.on_key(move |s: &mut S, key: &rune::KeyEvent, tx: &mut Tx| {
                // Enter and Space open it too; only a click picks the row itself.
                let opens = match &key.key {
                    Key::Right | Key::Enter => true,
                    Key::Text(t) => t == " ",
                    _ => false,
                };
                if opens && keys.is_some() {
                    on_sub(s, keys.clone());
                    tx.focus(&first, true);
                    return true;
                }
                match &trigger {
                    Some(trigger) if key.key == Key::Left => {
                        on_sub(s, None);
                        tx.focus(trigger, true);
                        true
                    }
                    _ => false,
                }
            });
        }
        if has_sub && item.act.is_none() {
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
