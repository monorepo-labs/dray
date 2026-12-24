use std::rc::Rc;

use rune::{
    Align, Color, Cursor, El, Icon, Key, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, icon, row, text,
};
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
    /// `PickerMenu`'s quiet rule between runs of a kind: inset and dotted.
    Dotted,
}

pub struct Item<S: 'static> {
    label: String,
    detail: Option<String>,
    icon: Option<&'static Icon>,
    leading: Option<Box<El>>,
    trailing: Option<Box<El>>,
    pointer: bool,
    hint: Option<String>,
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
            detail: None,
            icon: None,
            leading: None,
            trailing: None,
            pointer: false,
            hint: None,
            checked: None,
            danger: false,
            disabled: false,
            act: None,
            sub: Vec::new(),
            keep_open: false,
        }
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

    /// Something of the caller's in the icon's place, such as an app's own picture.
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(Box::new(e));
        self
    }

    /// Something of the caller's at the row's end. The label takes all the room before it.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(Box::new(e));
        self
    }

    /// The hand over the row, where React writes `cursor-pointer` on it.
    pub fn pointer(mut self) -> Self {
        self.pointer = true;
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
    align: Align,
    width: Option<f32>,
    least: f32,
    focus_return: bool,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
}

/// `min-w-32`.
const LEAST: f32 = 128.0;

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>, at: At, entries: Vec<Entry<S>>) -> Menu<S> {
        Menu {
            key: key.into(),
            at,
            align: Align::Start,
            width: None,
            least: LEAST,
            focus_return: true,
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

    /// As wide as its longest row, with no least width.
    pub fn hug(mut self) -> Self {
        self.least = 0.0;
        self
    }

    /// `align="end"`: the menu's far edge meets its trigger's.
    pub fn align_end(mut self) -> Self {
        self.align = Align::End;
        self
    }

    /// Leaves focus nowhere when it closes, as a prevented `onCloseAutoFocus` does.
    pub fn drop_focus(mut self) -> Self {
        self.focus_return = false;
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
        let (surface, sub) = rows.surface(&self.key, self.entries, self.width, self.least, self.sub.as_deref());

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
            At::Key(anchor, side) => {
                let surface = if self.focus_return {
                    surface.focus_return(&anchor)
                } else {
                    // Once it is gone, since closing hands focus back to what had it before.
                    surface.on_unmount(|_: &mut S, tx: &mut Tx| tx.blur())
                };
                surface.anchored_fit(anchor, side, self.align, 4.0)
            }
            At::Point(x, y) => surface.anchored_rect_fit([x, y, 0.0, 0.0], Side::Bottom, self.align, 0.0),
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
    fn surface(
        &self,
        key: &str,
        entries: Vec<Entry<S>>,
        width: Option<f32>,
        least: f32,
        open: Option<&str>,
    ) -> (El, Option<El>) {
        let c = &self.look.c;
        let mut list = col()
            .key(key)
            .role("menu")
            .focus_group()
            // Under `web_focus` an opening menu holds the focus itself, and only
            // something focusable hears the arrows.
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .min_w(width.unwrap_or(least))
            .padding(4.0)
            // Only where the window is shorter than the list, which `anchored_fit` then caps.
            .scroll(ScrollSpec::default());
        if let Some(width) = width {
            list = list.w(width);
        }
        // Named, or the menu keeps the focus itself and the arrows never reach a row.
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
                Entry::Dotted => dotted_rule(fade(c.border, 0.8)),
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
                        let (surface, _) = self.surface(&format!("{row_key}/sub"), entries, None, LEAST, None);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, Align::Start, 0.0));
                    }
                    self.row(row_key, item, has_sub, is_open)
                }
            });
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
        let mut e = row()
            .gap(6.0)
            .items_center()
            .children(item.leading.map(|e| *e))
            .children(item.icon.map(|i| icon(i, 16.0).color(ink)));
        let label = text(item.label.clone()).font(self.font).color(ink).truncate();
        e = match item.trailing {
            // Not by growing the label, whose own width a hugging menu is measured from.
            Some(trailing) => row()
                .gap(6.0)
                .items_center()
                .justify_between()
                .child(e.child(label).shrink())
                .child(*trailing),
            None => e.child(label).child(crate::grow()),
        };
        if let Some(hint) = item.hint {
            e = e.child(text(hint).font(type_::XS).color(c.muted_foreground));
        }
        if item.checked == Some(true) {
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
        let e = e.px(6.0).py(4.0).radius(radius::MD).fill(rest);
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
        if item.pointer {
            e = e.cursor(Cursor::Pointer);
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

/// `border-t border-dotted`, clear of the menu's edges.
fn dotted_rule(ink: Color) -> El {
    rune::canvas_with(move |[w, _], _| {
        let mut dots = rune::Shape::new();
        let mut x = 0.0;
        while x < w {
            dots = dots.rounded_rect([x, 0.0, 1.0, 1.0], 0.5, ink);
            x += 2.0;
        }
        dots
    })
    .h(1.0)
    .ml(8.0)
    .mr(8.0)
    .mt(4.0)
    .mb(4.0)
    .role("separator")
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_theme::{Palette, Theme};

    use super::*;

    fn view(_: &(), cx: &mut Cx<()>) -> El {
        cx.web_focus();
        let look = Theme::new(Palette::Default, true, false);
        let items = ["One", "Two"].map(|l| Item::new(l).on_select(|_: &mut (), _| {}).into());
        let mut layer = Layer::default();
        Menu::new("menu", At::Point(10.0, 10.0), items.into()).build(&look, &mut layer, |_, _| {});
        col().w_full().h_full().children(layer)
    }

    #[test]
    fn arrows_walk_a_menu_opened_with_the_pointer() {
        let mut rt = Runtime::new((), view, (300.0, 200.0), Env::new(true, 1.0));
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
