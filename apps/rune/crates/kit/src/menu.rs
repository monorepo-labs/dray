use std::rc::Rc;

use rune::{Align, Color, El, Icon, Key, ScrollSpec, Side, TextStyle, Transition, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Layer, Look, SHADOW_MD, headless, popover_surface, shadows};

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
    radio: bool,
    trailing: Option<Box<El>>,
    sub_width: Option<f32>,
    sub_max_h: Option<f32>,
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
            radio: false,
            trailing: None,
            sub_width: None,
            sub_max_h: None,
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

    /// `DropdownMenuRadioItem`: the room for its tick is kept whether or not it is on.
    pub fn radio(mut self, on: bool) -> Self {
        self.radio = true;
        self.checked(on)
    }

    /// Whatever the row ends in, in place of a submenu's own chevron. The row
    /// is a hover group, so it can take [`El::group_color`].
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(Box::new(e));
        self
    }

    /// A submenu's width, and how tall it grows before it scrolls.
    pub fn sub_size(mut self, width: Option<f32>, max_h: Option<f32>) -> Self {
        (self.sub_width, self.sub_max_h) = (width, max_h);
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
    on_sub: Option<OnSub<S>>,
    align: Align,
    min_width: f32,
}

/// Between the labels of a submenu and of one open inside it, in the name
/// `on_sub` is told: no label holds it.
const INTO: char = '\u{1f}';

/// React's `min-w-32`, and a submenu's `min-w-[96px]`.
const MIN_WIDTH: f32 = 128.0;
const SUB_MIN_WIDTH: f32 = 96.0;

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
            min_width: MIN_WIDTH,
        }
    }

    /// `min-w-*`, where the caller sets one and leaves the width to the rows.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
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
        };
        let shape = Shape {
            width: self.width,
            min_width: self.min_width,
            max_h: None,
        };
        let (surface, subs) = rows.surface(&self.key, self.entries, shape, "", self.sub.as_deref());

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
        layer.push(surface.children(subs));
    }
}

fn join(path: &str, label: &str) -> String {
    if path.is_empty() {
        return label.into();
    }
    format!("{path}{INTO}{label}")
}

struct Rows<'a, S: 'static> {
    look: &'a Look,
    font: TextStyle,
    close: Act<S>,
    on_sub: Option<OnSub<S>>,
}

#[derive(Clone, Copy)]
struct Shape {
    width: Option<f32>,
    min_width: f32,
    max_h: Option<f32>,
}

impl<S: 'static> Rows<'_, S> {
    /// The menu, and what is open off its rows: a submenu, and one off that.
    /// `path` names the menu itself, empty for the outermost.
    fn surface(
        &self,
        key: &str,
        entries: Vec<Entry<S>>,
        shape: Shape,
        path: &str,
        open: Option<&str>,
    ) -> (El, Vec<El>) {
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
            .min_w(shape.width.unwrap_or(shape.min_width))
            .padding(4.0);
        if let Some(width) = shape.width {
            list = list.w(width);
        }
        if let Some(h) = shape.max_h {
            list = list.max_h(h).scroll(ScrollSpec::default());
        }
        let mut subs = Vec::new();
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
                    let at = join(path, &item.label);
                    let is_open = has_sub && open.is_some_and(|o| o == at || o.starts_with(&format!("{at}{INTO}")));
                    if is_open {
                        let shape = Shape {
                            width: item.sub_width,
                            min_width: SUB_MIN_WIDTH,
                            max_h: item.sub_max_h,
                        };
                        let (surface, inner) = self.surface(&format!("{row_key}/sub"), entries, shape, &at, open);
                        subs.push(surface.anchored_fit(&row_key, Side::Right, Align::Start, 0.0));
                        subs.extend(inner);
                    }
                    self.row(row_key, key, item, has_sub, is_open, path)
                }
            });
        }
        let surface = shadows(popover_surface(self.look, list), SHADOW_MD)
            .radius(radius::LG)
            .border(1.0, fade(c.foreground, 0.1))
            .transition(Transition::opacity());
        (surface, subs)
    }

    fn row(&self, key: String, menu: &str, item: Item<S>, has_sub: bool, open: bool, path: &str) -> El {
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
            .children(item.icon.map(|i| icon(i, 16.0).color(ink)))
            .child(text(item.label.clone()).font(self.font).color(ink).truncate());
        // A radio row's tick is pinned, so a spacer would only add its gap.
        if !item.radio {
            e = e.child(crate::grow());
        }
        if let Some(hint) = item.hint {
            e = e.child(text(hint).font(type_::XS).color(c.muted_foreground));
        }
        if item.checked == Some(true) && !item.radio {
            let size = if item.detail.is_some() { 14.0 } else { 16.0 };
            e = e.child(icon(&lucide::CHECK, size).color(ink));
        }
        if let Some(trailing) = item.trailing {
            e = e.hover_group().child(*trailing);
        } else if has_sub {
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
        let mut e = e.px(6.0).py(4.0).radius(radius::MD).fill(rest);
        if item.radio {
            let tick = icon(&lucide::CHECK, 16.0).color(ink);
            let top = 4.0 + (self.font.line_height - 16.0) / 2.0;
            e = e
                .pr(32.0)
                .children((item.checked == Some(true)).then(|| tick.pin(None, Some(top), Some(8.0), None)));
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
            // A plain row in a submenu leaves that submenu open.
            let own = (!path.is_empty()).then(|| path.to_string());
            let name = if has_sub { Some(join(path, &item.label)) } else { own };
            let outer = (!path.is_empty()).then(|| path.rsplit_once(INTO).map(|(outer, _)| outer.to_string()));
            // Where the arrows go: into the submenu's first row, or back to the row it hangs off.
            let first = has_sub.then(|| format!("{key}/sub/0"));
            let owner = menu.strip_suffix("/sub").map(str::to_string);
            let (hover, press) = (on_sub.clone(), on_sub.clone());
            let (over, into, pressed) = (name.clone(), first.clone(), name.clone());
            e = e.on_hover_change(move |s: &mut S, on: bool, _: &mut Tx| {
                if on {
                    hover(s, over.clone());
                }
            });
            e = e.on_key(move |s: &mut S, key: &rune::KeyEvent, tx: &mut Tx| match key.key {
                Key::Right if into.is_some() => {
                    on_sub(s, name.clone());
                    tx.focus_when_shown(into.clone().unwrap_or_default(), true);
                    true
                }
                Key::Left => {
                    on_sub(s, outer.clone().flatten());
                    if let Some(owner) = &owner {
                        tx.focus(owner.clone(), true);
                    }
                    true
                }
                _ => false,
            });
            if let Some(first) = first {
                return e.on_press(move |s: &mut S, tx: &mut Tx| {
                    press(s, pressed.clone());
                    if tx.by_keys() {
                        tx.focus_when_shown(first.clone(), true);
                    }
                });
            }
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
