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

/// One line of a menu.
pub enum Entry<S: 'static> {
    Item(Item<S>),
    Label(String),
    Separator,
}

pub struct Item<S: 'static> {
    label: String,
    drawn: Option<Box<El>>,
    detail: Option<String>,
    icon: Option<&'static Icon>,
    mark: Option<Box<El>>,
    digit: Option<u8>,
    lead: Option<Box<El>>,
    hint: Option<String>,
    note: Option<String>,
    checked: Option<bool>,
    danger: bool,
    disabled: bool,
    act: Option<Act<S>>,
    sub: Vec<Entry<S>>,
    keep_open: bool,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Item<S> {
        Item {
            label: label.into(),
            drawn: None,
            detail: None,
            icon: None,
            mark: None,
            digit: None,
            lead: None,
            hint: None,
            note: None,
            checked: None,
            danger: false,
            disabled: false,
            act: None,
            sub: Vec::new(),
            keep_open: false,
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

    /// A glyph of the caller's own colours, where an icon stands.
    pub fn mark(mut self, mark: El) -> Self {
        self.mark = Some(Box::new(mark));
        self
    }

    /// The number key that picks this row, drawn as a cap where its check would
    /// be: a key for the row already picked does nothing, so that one draws none.
    pub fn digit(mut self, digit: u8) -> Self {
        self.digit = Some(digit);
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
    max_height: Option<f32>,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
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
            align: rune::Align::Start,
            width: None,
            max_height: None,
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

    /// Scrolls past this height.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = Some(height);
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
        let surface = match self.max_height {
            Some(height) => surface.max_h(height),
            None => surface,
        };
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
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
}

impl<S: 'static> Rows<'_, S> {
    /// The menu, and the submenu open off one of its rows.
    fn surface(&self, key: &str, entries: Vec<Entry<S>>, width: Option<f32>, open: Option<&str>) -> (El, Option<El>) {
        let c = &self.look.c;
        let mut list = col().padding(4.0);
        let mut sub = None;
        let mut digits = Vec::new();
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
                Entry::Item(mut item) => {
                    let row_key = format!("{key}/{i}");
                    let entries = std::mem::take(&mut item.sub);
                    let has_sub = !entries.is_empty();
                    let is_open = has_sub && open == Some(item.label.as_str());
                    if is_open {
                        let (surface, _) = self.surface(&format!("{row_key}/sub"), entries, None, None);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, rune::Align::Start, 0.0));
                    }
                    if let Some(digit) = item.digit.filter(|_| !item.disabled) {
                        digits.push((digit.to_string(), item.act.clone(), item.keep_open));
                    }
                    self.row(row_key, item, has_sub, is_open)
                }
            });
        }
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
        let mut surface = shadows(popover_surface(self.look, menu), SHADOW_MD)
            .radius(radius::LG)
            .border(1.0, fade(c.foreground, 0.1))
            .transition(Transition::opacity());
        if !digits.is_empty() {
            let close = self.close.clone();
            surface = surface.on_key(move |s: &mut S, key: &rune::KeyEvent, tx: &mut Tx| {
                let Key::Text(typed) = &key.key else { return false };
                if key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.logo {
                    return false;
                }
                let Some((_, act, keep)) = digits.iter().find(|(d, ..)| d == typed) else {
                    return false;
                };
                pick(s, tx, &close, act.as_ref(), *keep);
                true
            });
        }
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
        let marked = item.mark.is_some();
        let mut e = row()
            .gap(6.0)
            .items_center()
            .children(item.icon.map(|i| icon(i, 16.0).color(ink)))
            .children(item.mark.or(item.lead).map(|m| *m));
        // `pr-8`, and what ends the row at `right-2` inside it.
        let slot = marked || item.digit.is_some();
        let label = text(item.label.clone()).font(self.font).color(ink);
        e = match slot {
            true => e.child(label.wrap().grow(1.0).shrink()),
            false => e.child(label.truncate()).child(crate::grow()),
        };
        if let Some(hint) = item.hint {
            e = e.child(text(hint).font(type_::XS).color(c.muted_foreground));
        }
        if let Some(note) = item.note {
            e = e.child(text(note).font(self.font).color(c.muted_foreground).shrink_by(0.0));
        }
        if slot {
            let cap = |d: u8| crate::field::keycap(self.look, &d.to_string(), self.look.var("--accent-foreground"));
            let end = match item.checked {
                Some(true) => Some(icon(&lucide::CHECK, 16.0).color(ink)),
                _ => item.digit.map(cap),
            };
            e = e
                .hover_group()
                .child(row().w(20.0).ml(-2.0).justify_end().children(end));
        } else if item.checked == Some(true) {
            let size = if item.detail.is_some() { 14.0 } else { 16.0 };
            e = e.child(icon(&lucide::CHECK, size).color(ink));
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
        // A drawn row brings its own padding.
        let e = item.drawn.map_or_else(|| e.px(6.0).py(4.0), |drawn| *drawn);
        let e = e.radius(radius::MD).fill(rest);
        let e = if slot { e.pr(8.0) } else { e };
        let mut wired = headless::MenuItem::new(&key, item.label.clone())
            .disabled(item.disabled)
            .visual(e);
        if let Some(on) = item.checked {
            wired = if slot { wired.checked(on) } else { wired.radio(on) };
        }
        if has_sub {
            wired = wired.expanded(open);
        }
        let mut e = wired
            // The arrows start from the row picked, but from the top in a checkbox menu, as Radix has it.
            .build_menu_item(key, item.checked == Some(true) && !slot)
            .focus_highlight(lit);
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
            pick(s, tx, &close, act.as_ref(), keep);
        })
    }
}

fn pick<S>(s: &mut S, tx: &mut Tx, close: &Act<S>, act: Option<&Act<S>>, keep: bool) {
    if !keep {
        close(s, tx);
    }
    if let Some(act) = act {
        act(s, tx);
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, KeyEvent, Mods, Runtime};
    use ui_theme::Palette;

    use super::*;

    #[derive(Default)]
    struct Held {
        shut: bool,
        picked: Vec<&'static str>,
    }

    fn view(held: &Held, _: &mut Cx<Held>) -> El {
        let look = Look::new(Palette::Default, true, false);
        let mut layer = Layer::default();
        if !held.shut {
            let row = |digit: u8, name: &'static str| {
                let item = Item::new(name).mark(el()).checked(name == "two").digit(digit);
                Entry::Item(item.on_select(move |held: &mut Held, _| held.picked.push(name)))
            };
            let rows = vec![row(1, "one"), row(2, "two"), row(3, "three")];
            Menu::new("menu", At::Point(0.0, 0.0), rows)
                .build(&look, &mut layer, |held: &mut Held, _| held.shut = true);
        }
        col().w_full().h_full().children(layer)
    }

    fn open() -> Runtime<Held> {
        let mut rt = Runtime::new(Held::default(), view, (300.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<Held>, key: Key) {
        let mods = Mods::default();
        rt.key(KeyEvent { key, mods });
        rt.frame(0.0);
    }

    #[test]
    fn a_digit_picks_its_row_and_shuts_the_menu() {
        let mut rt = open();
        press(&mut rt, Key::Text("3".into()));
        assert_eq!(rt.state.picked, ["three"]);
        assert!(rt.state.shut);
        let mut rt = open();
        press(&mut rt, Key::Text("4".into()));
        assert!(rt.state.picked.is_empty() && !rt.state.shut);
    }

    #[test]
    fn a_digit_with_a_modifier_is_somebody_elses() {
        let mut rt = open();
        let mods = Mods {
            alt: true,
            ..Mods::default()
        };
        let key = Key::Text("3".into());
        rt.key(KeyEvent { key, mods });
        rt.frame(0.0);
        assert!(rt.state.picked.is_empty() && !rt.state.shut);
    }

    /// Radix starts a menu of checkboxes at its first row, checked or not.
    #[test]
    fn the_arrows_start_from_the_top() {
        let mut rt = open();
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.picked, ["one"]);
    }

    fn plain(_: &(), cx: &mut Cx<()>) -> El {
        cx.web_focus();
        let look = Look::new(Palette::Default, true, false);
        let items = ["One", "Two"].map(|l| Item::new(l).on_select(|_: &mut (), _| {}).into());
        let mut layer = Layer::default();
        Menu::new("menu", At::Point(10.0, 10.0), items.into()).build(&look, &mut layer, |_, _| {});
        col().w_full().h_full().children(layer)
    }

    #[test]
    fn arrows_walk_a_menu_opened_with_the_pointer() {
        let mut rt = Runtime::new((), plain, (300.0, 200.0), Env::new(true, 1.0));
        let focused = |rt: &Runtime<()>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        rt.frame(0.0);
        assert_eq!(focused(&rt).as_deref(), Some("menu"));
        rt.key(Key::Down.into());
        rt.frame(0.0);
        assert_eq!(focused(&rt).as_deref(), Some("menu/0"));
        rt.key(Key::Down.into());
        rt.frame(0.0);
        assert_eq!(focused(&rt).as_deref(), Some("menu/1"));
    }
}
