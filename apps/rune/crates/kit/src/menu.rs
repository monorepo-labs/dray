use std::rc::Rc;

use rune::{Color, El, Icon, Key, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_LG, SHADOW_MD, headless, popover_surface, shadows};

type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type OnSub<S> = Rc<dyn Fn(&mut S, Option<String>)>;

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
    /// A line of the caller's own, which nothing picks.
    Line(El),
    /// Items side by side, sharing the width: a question's two answers.
    Row(Vec<Item<S>>),
}

pub struct Item<S: 'static> {
    label: String,
    drawn: Option<Box<El>>,
    detail: Option<String>,
    icon: Option<&'static Icon>,
    lead: Option<Box<El>>,
    hint: Option<String>,
    note: Option<String>,
    checked: Option<bool>,
    danger: bool,
    disabled: bool,
    act: Option<Act<S>>,
    sub: Vec<Entry<S>>,
    keep_open: bool,
    content: Option<El>,
    cap: Option<String>,
    icon_size: f32,
    filled: bool,
    centred: bool,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Item<S> {
        Item {
            label: label.into(),
            drawn: None,
            detail: None,
            icon: None,
            lead: None,
            hint: None,
            note: None,
            checked: None,
            danger: false,
            disabled: false,
            act: None,
            sub: Vec::new(),
            keep_open: false,
            content: None,
            cap: None,
            icon_size: 16.0,
            filled: false,
            centred: false,
        }
    }

    /// The whole row as the caller draws it, padding included. The label goes on naming it.
    pub fn drawn(mut self, e: El) -> Self {
        self.drawn = Some(Box::new(e));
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

    /// A drawn mark where the icon goes: a bot's face, 16 points square.
    pub fn lead(mut self, lead: El) -> Self {
        self.lead = Some(Box::new(lead));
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

    /// Drawn in the label's place, which is still what a screen reader says.
    pub fn content(mut self, content: El) -> Self {
        self.content = Some(content);
        self
    }

    /// A keycap at the row's end, for a key that picks it.
    pub fn cap(mut self, cap: impl Into<String>) -> Self {
        self.cap = Some(cap.into());
        self
    }

    /// `context-menu.tsx` draws its items' glyphs at 14px, a submenu's own at 16.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// Tinted at rest too, as the second press of a Delete is.
    pub fn filled(mut self) -> Self {
        self.filled = true;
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
    align: rune::Align,
    width: Option<f32>,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<OnSub<S>>,
}

/// What a submenu's key adds to the key of the row it hangs off.
const SUB: &str = "/sub";

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>, at: At, entries: Vec<Entry<S>>) -> Menu<S> {
        Menu {
            key: key.into(),
            at,
            align: rune::Align::Start,
            width: None,
            font: TEXT,
            entries,
            sub: None,
            on_sub: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Lines its far edge up with the trigger's, for one at the end of a row.
    pub fn align_end(mut self) -> Self {
        self.align = rune::Align::End;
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
        let (surface, sub) = rows.surface(&self.key, self.entries, self.width, self.sub.as_deref());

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
    on_sub: Option<OnSub<S>>,
}

impl<S: 'static> Rows<'_, S> {
    /// The menu, and the submenu open off one of its rows.
    fn surface(&self, key: &str, entries: Vec<Entry<S>>, width: Option<f32>, open: Option<&str>) -> (El, Option<El>) {
        let c = &self.look.c;
        let mut list = col().padding(4.0);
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
                Entry::Line(line) => line,
                Entry::Row(items) => {
                    let cell = |(n, mut item): (usize, Item<S>)| {
                        item.centred = true;
                        self.row(format!("{key}/{i}/{n}"), item, false, false).grow(1.0)
                    };
                    row().mt(4.0).gap(4.0).children(items.into_iter().enumerate().map(cell))
                }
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
                        let (surface, _) = self.surface(&format!("{row_key}{SUB}"), entries, None, None);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, rune::Align::Start, 0.0));
                    }
                    self.row(row_key, item, has_sub, is_open)
                }
            });
        }
        let shadow = if key.ends_with(SUB) { SHADOW_LG } else { SHADOW_MD };
        // More rows than the window has room for scroll inside it.
        let rows = col()
            .key(format!("{key}/rows"))
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list.w_full());
        let mut menu = col()
            .key(key)
            .role("menu")
            .focus_group()
            // Under `web_focus` an opening menu holds the focus itself, and only
            // something focusable hears the arrows.
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .min_w(width.unwrap_or(128.0))
            .min_h(0.0)
            .child(rows);
        if let Some(width) = width {
            menu = menu.w(width);
        }
        let surface = shadows(popover_surface(self.look, menu), shadow)
            .radius(radius::LG)
            // Tailwind's `ring-1` is a shadow: it lies over the page, not over the menu.
            .outline(1.0, 0.0, fade(c.foreground, 0.1))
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
        let rest = if open {
            lit
        } else if item.filled {
            fade(c.destructive, 0.1)
        } else {
            Color::TRANSPARENT
        };
        let glyph = |i, size| icon(i, size).color(ink);
        let label = || text(item.label.clone()).font(self.font).color(ink).truncate();
        let lead = row()
            .min_w(0.0)
            .shrink()
            .gap(6.0)
            .items_center()
            .children(item.icon.map(|i| icon(i, item.icon_size).color(ink)))
            .children(item.lead.map(|m| *m))
            .child(item.content.unwrap_or_else(label));
        let trail = [
            item.cap.map(|cap| crate::kbd(self.look, &cap)),
            item.hint
                .map(|hint| text(hint).font(type_::XS).color(c.muted_foreground)),
            item.note
                .map(|note| text(note).font(self.font).color(c.muted_foreground).shrink_by(0.0)),
            (item.checked == Some(true))
                .then(|| glyph(&lucide::CHECK, if item.detail.is_some() { 14.0 } else { 16.0 })),
            has_sub.then(|| glyph(&lucide::CHEVRON_RIGHT, 16.0)),
        ];
        let e = row()
            .gap(6.0)
            .items_center()
            .child(lead)
            .children(trail.into_iter().flatten());
        let e = if item.centred {
            e.justify_center()
        } else {
            e.justify_between()
        };
        let e = match item.detail {
            Some(detail) => {
                let detail = text(detail)
                    .font(type_::UI)
                    .color(c.muted_foreground)
                    .group_color(self.look.var("--accent-foreground"))
                    .wrap();
                col().hover_group().child(e).child(detail)
            }
            None => e,
        };
        // A drawn row brings its own padding.
        let e = item.drawn.map_or_else(|| e.px(6.0).py(4.0), |drawn| *drawn);
        let e = e.radius(radius::MD).fill(rest);
        let mut wired = headless::MenuItem::new(&key, item.label.clone())
            .disabled(item.disabled)
            .visual(e);
        if let Some(on) = item.checked {
            wired = wired.radio(on);
        }
        if has_sub {
            wired = wired.expanded(open);
        }
        let own = key.clone();
        let parent = own.rsplit_once(SUB).map(|(parent, _)| parent);
        let mut e = wired
            .build_menu_item(key, item.checked == Some(true))
            .focus_highlight(lit);
        if item.disabled {
            return e.dim(0.5);
        }
        if let Some(on_sub) = self.on_sub.clone() {
            // The row a submenu's own row hangs under. The pointer on one of
            // those keeps the submenu, where on any other row it changes it.
            let parent = parent.map(String::from);
            let name = has_sub.then(|| item.label.clone());
            let first = format!("{own}{SUB}/0");
            if parent.is_none() {
                let (on_sub, name) = (on_sub.clone(), name.clone());
                e = e.on_hover_change(move |s: &mut S, on: bool, _: &mut Tx| {
                    if on {
                        on_sub(s, name.clone());
                    }
                });
            }
            if has_sub {
                let (on_sub, name, first) = (on_sub.clone(), name.clone(), first.clone());
                e = e.on_press(move |s: &mut S, tx: &mut Tx| {
                    on_sub(s, name.clone());
                    // Return and Space go in, as Right does. A click leaves the focus here.
                    if tx.focus_visible() {
                        tx.focus_when_shown(first.clone(), true);
                    }
                });
            }
            e = e.on_key(move |s: &mut S, key: &rune::KeyEvent, tx: &mut Tx| match key.key {
                Key::Right if name.is_some() => {
                    on_sub(s, name.clone());
                    tx.focus_when_shown(first.clone(), true);
                    true
                }
                Key::Left if parent.is_some() => {
                    on_sub(s, None);
                    tx.focus(parent.clone().unwrap_or_default(), true);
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

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_theme::{Palette, Theme};

    use super::*;

    #[derive(Default)]
    struct State {
        sub: Option<String>,
        closed: bool,
    }

    fn view(state: &State, cx: &mut Cx<State>) -> El {
        cx.web_focus();
        let look = Theme::new(Palette::Default, true, false);
        let item = |label: &str| Item::new(label);
        let entries: Vec<Entry<State>> = vec![
            item("Fork")
                .submenu(vec![item("Worktree").into(), item("Here").into()])
                .into(),
            item("Pin").into(),
            item("Delete").into(),
        ];
        let mut layer = Vec::new();
        Menu::new("menu", At::Point(10.0, 10.0), entries)
            .submenus(state.sub.clone(), |s: &mut State, sub| s.sub = sub)
            .build(&look, &mut layer, |s: &mut State, _| s.closed = true);
        el().w_full().h_full().children(layer)
    }

    #[test]
    fn arrows_enter_a_menu_and_go_in_and_out_of_a_submenu() {
        let mut rt = Runtime::new(State::default(), view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let mut press = |key: Key| {
            rt.key(key.into());
            rt.frame(0.0);
            let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
            (focused.unwrap_or_default(), rt.state.sub.clone())
        };
        let at = |key: &str, sub: Option<&str>| (key.to_string(), sub.map(String::from));
        assert_eq!(press(Key::Down), at("menu/0", None));
        assert_eq!(press(Key::Right), at("menu/0/sub/0", Some("Fork")));
        assert_eq!(press(Key::Down), at("menu/0/sub/1", Some("Fork")));
        assert_eq!(press(Key::Left), at("menu/0", None));
        assert_eq!(press(Key::Down), at("menu/1", None));
    }

    #[test]
    fn up_enters_a_menu_from_its_end() {
        let mut rt = Runtime::new(State::default(), view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.key(Key::Up.into());
        rt.frame(0.0);
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some("menu/2"));
    }
}
