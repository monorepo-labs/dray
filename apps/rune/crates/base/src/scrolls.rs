//! A box that scrolls with a bar beside what is in it, as a browser lays one out.

use std::collections::HashSet;

use rune::{El, ScrollPos, ScrollSpec, Tx};

use crate::App;
use crate::theme::{SCROLL_BAR, ScrollBar, overfull};

/// The boxes with more in them than fits, by key.
#[derive(Default)]
struct Over(HashSet<String>);

impl App {
    /// Has `e` scroll, under `key`. The bar takes its room off `right`'s side
    /// only while there is one. It goes on last, since it wraps `e` in a box.
    pub fn scrolls(&self, key: impl Into<String>, right: f32, e: El) -> El {
        let key = key.into();
        let held = self.part::<Over>().is_some_and(|o| o.0.contains(&key));
        let mut e = e;
        let over = overfull(&key, &mut e, held);
        e.key(key.clone())
            .scroll(ScrollSpec::default())
            .pr(right + if over { SCROLL_BAR } else { 0.0 })
            .on_scroll_offset_state(move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
                let held = &mut app.part_mut::<Over>().0;
                let moved = match at.max[1] > 0.5 {
                    true => held.insert(key.clone()),
                    false => held.remove(&key),
                };
                if !moved {
                    tx.live_only();
                }
            })
            .scroll_bar_styled(self.look().scroll_bar())
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime, col, el};

    use super::*;

    #[test]
    fn the_bar_takes_its_room_only_while_there_is_one() {
        let view = |app: &App, _: &mut Cx<App>| {
            let row = el().key("row").w_full().h(app.nav.panel_foot);
            col()
                .size(100.0, 100.0)
                .child(app.scrolls("box", 10.0, col().w_full().grow(1.0).min_h(0.0).child(row)))
        };
        let mut rt = Runtime::new(App::bare(), view, (100.0, 100.0), Env::new(true, 1.0));
        for (tall, wide) in [(50.0, 90.0), (300.0, 90.0 - SCROLL_BAR), (50.0, 90.0)] {
            rt.update(|app, _| app.nav.panel_foot = tall);
            rt.frame(0.1);
            rt.frame(0.1);
            let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("row"));
            assert_eq!(row.expect("drawn").target[2], wide, "{tall}");
        }
    }
}
