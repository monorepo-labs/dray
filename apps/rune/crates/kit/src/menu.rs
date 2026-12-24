use std::rc::Rc;

use rune::{Color, El, Icon, Key, Side, TextStyle, Transition, Tx, col, el, icon, row, text};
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
    detail: Option<String>,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    hint: Option<String>,
    tail: Option<El>,
    label_max: Option<f32>,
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
            lead: None,
            hint: None,
            tail: None,
            label_max: None,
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

    /// A picture of the caller's own in the icon's place: a face, a quiet mark.
    /// One with `group_color` takes the row's lit ink, as React's icons do.
    pub fn lead(mut self, lead: El) -> Self {
        self.lead = Some(lead);
        self
    }

    /// At the row's end, 16px clear of the label: keycaps, a word in the row's own size.
    pub fn tail(mut self, tail: El) -> Self {
        self.tail = Some(tail);
        self
    }

    /// Cuts a label past `width` with an ellipsis.
    pub fn label_max(mut self, width: f32) -> Self {
        self.label_max = Some(width);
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

    /// Opens beside the row. With `on_select` as well, a click or Enter on the
    /// row runs that, and the pointer or → opens these.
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
    min_width: f32,
    font: TextStyle,
    entries: Vec<Entry<S>>,
    sub: Option<String>,
    on_sub: Option<Rc<dyn Fn(&mut S, Option<String>)>>,
    returns: bool,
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
            min_width: 128.0,
            font: TEXT,
            entries,
            sub: None,
            on_sub: None,
            returns: true,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The least it and its submenus take, sized by their rows past that.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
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

    /// Leaves the keys alone as it closes, rather than handing them to its trigger.
    pub fn no_focus_return(mut self) -> Self {
        self.returns = false;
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
            min_width: self.min_width,
            close: close.clone(),
            on_sub: self.on_sub,
        };
        let (surface, sub) = rows.surface(&self.key, self.entries, self.width, self.sub.as_deref(), false);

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
            At::Key(anchor, side) => match self.returns {
                true => surface.focus_return(&anchor),
                false => surface,
            }
            .anchored_fit(anchor, side, self.align, 4.0),
            At::Point(x, y) => surface.anchored_rect_fit([x, y, 0.0, 0.0], Side::Bottom, rune::Align::Start, 0.0),
        };
        layer.push(surface.children(sub));
    }
}

struct Rows<'a, S: 'static> {
    look: &'a Look,
    font: TextStyle,
    min_width: f32,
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
        open: Option<&str>,
        nested: bool,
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
            .min_w(width.unwrap_or(self.min_width))
            .padding(4.0);
        if let Some(width) = width {
            list = list.w(width);
        }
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
                Entry::Item(mut item) => {
                    let row_key = format!("{key}/{i}");
                    let entries = std::mem::take(&mut item.sub);
                    let has_sub = !entries.is_empty();
                    let is_open = has_sub && open == Some(item.label.as_str());
                    if is_open {
                        let (surface, _) = self.surface(&format!("{row_key}/sub"), entries, None, None, true);
                        sub = Some(surface.anchored_fit(&row_key, Side::Right, rune::Align::Start, 0.0));
                    }
                    self.row(row_key, item, has_sub, is_open, nested)
                }
            });
        }
        let surface = shadows(popover_surface(self.look, list), SHADOW_MD)
            .radius(radius::LG)
            // Around the surface, as `ring-1` is: inside, it would lighten the popover's own edge.
            .box_shadow(rune::Shadow {
                color: fade(c.foreground, 0.1),
                x: 0.0,
                y: 0.0,
                blur: 0.0,
                spread: 1.0,
                inset: false,
            })
            .transition(Transition::opacity());
        (surface, sub)
    }

    fn row(&self, key: String, item: Item<S>, has_sub: bool, open: bool, nested: bool) -> El {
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
        // Where the arrow keys go: into its submenu, and back out of this one.
        let first = format!("{key}/sub/0");
        let up = key.rsplit_once("/sub/").map(|(up, _)| up.to_string());
        let label = text(item.label.clone()).font(self.font).color(ink).truncate();
        let rest = if open { lit } else { Color::TRANSPARENT };
        let mut e = row()
            .gap(6.0)
            .items_center()
            .children(item.lead)
            .children(item.icon.map(|i| icon(i, 16.0).color(ink)))
            .child(match item.label_max {
                Some(max) => label.max_w(max),
                None => label,
            })
            .child(crate::grow());
        if let Some(tail) = item.tail {
            e = e.child(row().pl(16.0 - 6.0).child(tail));
        }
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
            e = col().child(e).child(detail);
        }
        let e = e.px(6.0).py(4.0).radius(radius::MD).fill(rest).hover_group();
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
        if item.disabled {
            return e.dim(0.5);
        }
        let name = has_sub.then(|| item.label.clone());
        if let Some(on_sub) = self.on_sub.clone() {
            let (hover, keys, name, first) = (on_sub.clone(), name.clone(), name.clone(), first.clone());
            e = e.on_hover_change(move |s: &mut S, on: bool, _: &mut Tx| {
                // A submenu's own rows leave it open.
                if on && !nested {
                    hover(s, name.clone());
                }
            });
            e = e.on_key(move |s: &mut S, key: &rune::KeyEvent, tx: &mut Tx| match key.key {
                Key::Right if keys.is_some() => {
                    on_sub(s, keys.clone());
                    tx.focus(first.clone(), true);
                    true
                }
                Key::Left => {
                    on_sub(s, None);
                    if let Some(up) = &up {
                        tx.focus(up.clone(), true);
                    }
                    true
                }
                _ => false,
            });
        }
        if has_sub && item.act.is_none() {
            let Some(on_sub) = self.on_sub.clone() else { return e };
            return e.on_press(move |s: &mut S, tx: &mut Tx| {
                on_sub(s, name.clone());
                if tx.focus_visible() {
                    tx.focus(first.clone(), true);
                }
            });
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
