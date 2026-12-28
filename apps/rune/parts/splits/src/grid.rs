//! Any number of chats in columns (`SplitView.tsx`). One composer serves the
//! focused pane, the selected task, so a press anywhere in a pane focuses it,
//! and the pane's header is what says which one that is.

use rune::{Anim, Curve, Easing, El, Tx, col, el, icon, row, text};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Size, Tip, Variant, shortcut_keys};
use ui_base::store::one_line;
use ui_base::store::split::{Region, Split};
use ui_base::theme::{Palette, fade};
use ui_base::{App, Place, Shortcut, hint, type_};
use ui_splits::{groups, session};

use crate::{chat, keys, state, still, trailing, zone};

pub fn grid(app: &App, grid: &Split, focused: &str) -> El {
    let look = app.look();
    // Composing into the focused pane, so every other transcript gives way.
    let composing = state(app).typed.as_deref() == Some(focused);
    let order = grid.pane_order();
    let columns = grid.columns.iter().enumerate().map(|(i, column)| {
        let sideways =
            |id: &String| session::hint(app, id).filter(|(region, _)| matches!(region, Region::Left | Region::Right));
        // A left or right drop makes a column, so its preview takes the
        // column's height and not the pane's under the pointer.
        let over = column.iter().find_map(sideways);
        let over = over.and_then(|(region, label)| zone::drop_zone(app, region, label));
        let panes = column.iter().enumerate().filter_map(|(at, id)| {
            let item = app.store.session(id)?;
            let number = order.iter().position(|o| o == id)? + 1;
            let pane = Pane {
                item,
                focused: id == focused,
                number,
                dimmed: composing && id != focused,
            };
            let line = (at > 0).then(|| edge(look.c.hairline_strong));
            Some((line, pane.draw(app)))
        });
        let mut stack = col().key(column.join(",")).grow(1.0).min_w(0.0).h_full().min_h(0.0);
        if i > 0 {
            // Inside its share of the width, as a border is.
            let line = el().pin(Some(0.0), Some(0.0), None, Some(0.0)).w(1.0);
            stack = stack.pl(1.0).child(line.fill(look.c.hairline_strong));
        }
        for (line, pane) in panes {
            stack = stack.children(line).child(pane);
        }
        still(stack).children(over).child_exit_motion(Anim::INSTANT)
    });
    // A line over the top: the titlebar draws none of its own, and the pane
    // headers would read as a second line of its row.
    col()
        .key("split-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(edge(look.c.hairline))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child_exit_motion(Anim::INSTANT)
                .children(columns),
        )
}

fn edge(ink: rune::Color) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(ink)
}

struct Pane<'a> {
    item: &'a SessionIndexItem,
    focused: bool,
    /// Its place in the order "Focus pane" counts in.
    number: usize,
    dimmed: bool,
}

impl Pane<'_> {
    fn draw(&self, app: &App) -> El {
        let id = &self.item.session_id;
        let key = format!("pane/{id}");
        let hint = session::hint(app, id).filter(|(r, _)| !matches!(r, Region::Left | Region::Right));
        let zone = hint.and_then(|(region, label)| zone::drop_zone(app, region, label));
        let opacity = if self.dimmed { 0.35 } else { 1.0 };
        let body = ui_base::kit::moves(col().children(chat(app, id)))
            .key(format!("{key}/chat"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .opacity(opacity)
            .opacity_motion(Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0)));
        let mut pane = col()
            .key(key.clone())
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .children(app.draw(Place::ChatBackdrop(Some(id))))
            .child(self.header(app, &key))
            .child(body)
            .children(zone);
        if !self.focused {
            let (press, within) = (id.clone(), id.clone());
            // Ahead of the press's own target, so a button in the chat acts on
            // a pane already focused. Closing one must not first make it the
            // one the composer serves.
            pane = pane
                .on_any_press(move |app: &mut App, _, _, tx: &mut Tx| {
                    let over = |key: String| tx.is_hovered(&key);
                    if over(format!("pane/{press}")) && !over(close_key(&press)) {
                        groups::focus(app, &press, tx);
                    } else {
                        tx.live_only();
                    }
                })
                .on_focus_within_change(move |app: &mut App, on: bool, tx: &mut Tx| {
                    // Keyboard focus coming in is the same claim.
                    if on && !tx.is_hovered(&close_key(&within)) {
                        groups::focus(app, &within, tx);
                    }
                });
        }
        session::target(app, id, still(pane).child_exit_motion(Anim::INSTANT))
    }

    /// The titlebar's own row less its tabs. The focused one's fill says where
    /// the composer sends.
    fn header(&self, app: &App, key: &str) -> El {
        let look = app.look();
        let (item, muted) = (self.item, look.c.muted_foreground);
        let words = |s: String, ink| text(s).font(type_::UI).color(ink).nowrap();
        let title = text(one_line(&item.title))
            .font(if self.focused {
                type_::medium(type_::UI)
            } else {
                type_::UI
            })
            .color(if self.focused { look.c.foreground } else { muted })
            .truncate();
        let named = row()
            .min_w(0.0)
            .shrink()
            .items_center()
            .gap(6.0)
            .child(words(groups::project_title(&item.project_path), muted).shrink_by(0.0))
            .child(words("/".into(), fade(muted, 0.5)).shrink_by(0.0).a11y_hidden())
            .child(title);
        let branch = ui_prs::session_branch(item, None).map(|branch| {
            row()
                .key("branch")
                .min_w(0.0)
                .shrink()
                .items_center()
                .gap(4.0)
                .child(icon(&dray::GIT_BRANCH, 14.0).color(muted).shrink_by(0.0))
                .child(text(branch).font(type_::UI).color(muted).truncate())
        });
        // The whole chord, not a bare digit: any of them may be rebound.
        let caps = state(app).held && !self.focused && self.number <= 9;
        let end = if caps {
            shortcut_keys(look, &keys::caps(app, self.number as u8))
        } else {
            Some(self.close(app))
        };
        let mut header = row()
            .key(format!("{key}/header"))
            .w_full()
            .h(32.0)
            .shrink_by(0.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .pb(1.0)
            .child_exit_motion(Anim::INSTANT)
            .child(named)
            .children(branch)
            .children(end.map(|e| trailing(still(e)).key("end")))
            .child(
                el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .key("hairline")
                    .h(1.0)
                    .fill(look.c.hairline),
            );
        if self.focused {
            // Softened in the default light palette alone, where the whole of
            // it is darker than the lit sidebar row it is borrowed from.
            let soft = look.palette == Palette::Default && !look.dark;
            let accent = look.var("--sidebar-accent");
            let mark = el().pin(Some(0.0), Some(0.0), None, Some(1.0)).key("mark").w(2.0);
            header = header
                .fill(if soft { fade(accent, 0.6) } else { accent })
                .child(still(mark).fill(look.c.primary));
        }
        session::grip(header, item.session_id.clone(), one_line(&item.title))
    }

    fn close(&self, app: &App) -> El {
        let look = app.look();
        let id = self.item.session_id.clone();
        let key = close_key(&id);
        let mut button = Button::new(key.clone())
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .name("Close pane")
            .icon(&lucide::X)
            .rest_ink(if self.focused {
                look.c.foreground
            } else {
                look.c.muted_foreground
            })
            .build(look)
            .on_press(move |app: &mut App, tx: &mut Tx| groups::close(app, &id, tx));
        if self.focused {
            // Ghost's own hover is the fill the header already wears.
            button = button.hover_fill(fade(look.c.foreground, if look.dark { 0.15 } else { 0.1 }));
        }
        app.tip(&key, button, Tip::empty().keys(hint(app, &[Shortcut::TabClose])))
    }
}

fn close_key(id: &str) -> String {
    format!("pane/{id}/close")
}
