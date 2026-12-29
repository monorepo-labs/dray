//! The space switcher in the titlebar (`SpaceSwitcher`), and what the rail's
//! shares with it.

use rune::{El, GridTrack, Side, Tx, el, row, text};
use ui_base::kit::{Entry, Item, TRANSITION};
use ui_base::{App, type_};

use crate::dots;
use crate::filter::{SPACE_BAND, change_space, reveal};
use crate::hover::{self, SPACES};
use crate::scope::Scope;

/// Spaces before the switcher is a menu too.
const MENU_FROM: usize = 4;
const ALL: &str = "All Spaces";

pub fn has_menu(scope: &Scope) -> bool {
    scope.spaces.len() >= MENU_FROM
}

pub fn name(scope: &Scope) -> &str {
    scope.space.as_deref().unwrap_or(ALL)
}

/// Where the space in force sits, All first.
pub fn at(scope: &Scope) -> usize {
    let at = scope.spaces.iter().position(|s| scope.space.as_ref() == Some(s));
    at.map_or(0, |i| i + 1)
}

/// Steps to the next space, wrapping: a click has no direction.
pub fn tap(app: &mut App, tx: &mut Tx) {
    hover::clicked(app, SPACES);
    let scope = Scope::of(app);
    let next = scope.spaces.get(at(&scope)).cloned();
    change_space(app, next, tx);
}

/// Every space, All first.
pub fn rows(app: &App) -> Vec<Entry<App>> {
    let scope = Scope::of(app);
    let names = scope.spaces.iter().cloned().map(Some);
    let row = |space: Option<String>| {
        Item::new(space.clone().unwrap_or(ALL.into()))
            .checked(space == scope.space)
            .truncate()
            .on_select(move |app: &mut App, tx| change_space(app, space.clone(), tx))
            .into()
    };
    std::iter::once(None).chain(names).map(row).collect()
}

/// Every name in one cell, all but the current one hidden, so the box is as
/// wide as the longest and a step moves nothing beside it.
pub fn switcher(app: &App) -> Option<El> {
    let scope = Scope::of(app);
    if scope.spaces.is_empty() || app.rail() {
        return None;
    }
    let look = app.look();
    let at = at(&scope);
    let names = std::iter::once(ALL).chain(scope.spaces.iter().map(String::as_str));
    let names = names.enumerate().map(|(i, name)| {
        let name = text(name)
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .group_color(look.c.foreground)
            .group_motion(TRANSITION, TRANSITION)
            .truncate();
        let cell = row().justify_center().min_w(0.0).grid_place(0, 1, 0, 1).child(name);
        if i == at { cell } else { cell.opacity(0.0).a11y_hidden() }
    });
    let grid = el().grid_columns(&[GridTrack::fr(1.0)]).max_w(112.0).children(names);
    // Out of flow, so the name lines up with what sits beside it. Never `inert`,
    // whose insides take no part in the band's hover and would stay hidden.
    let track = dots::track(look, scope.spaces.len() + 1, at, |e| reveal(e, false));
    let track = row()
        .justify_center()
        .pin(Some(0.0), Some(type_::UI.line_height), Some(0.0), None)
        .child(track);
    let menu = has_menu(&scope);
    let face = row()
        .key(SPACE_BAND)
        .role("button")
        .label(name(&scope).to_string())
        .hover_group_pointer()
        .items_center()
        .px(6.0)
        .cursor(rune::Cursor::Pointer)
        .no_focus_ring()
        .child(grid)
        .child(track)
        .on_press(tap);
    let face = crate::filter::band_keys(face, menu.then_some((SPACES, SPACE_BAND, Side::Bottom)), tap);
    if !menu {
        return Some(face);
    }
    Some(face.on_hover_change(|app: &mut App, on: bool, _: &mut Tx| {
        hover::over_trigger(app, SPACES, hover::at(SPACE_BAND, Side::Bottom), on)
    }))
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime};
    use ui_base::json;

    use super::*;

    #[test]
    fn the_dots_show_while_the_pointer_is_on_the_name() {
        let mut app = crate::filter::tests::app();
        app.prefs.set("ade.spaces", json!(["Work", "Home"]));
        let view = |app: &App, _: &mut Cx<App>| row().size(240.0, 60.0).children(switcher(app));
        let mut rt = Runtime::new(app, view, (240.0, 60.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let dots = |rt: &Runtime<App>| {
            let track = |e: &rune::ElementInfo| (e.rect[2..] == [36.0, 6.0]).then_some(e.opacity);
            rt.elements().iter().filter_map(track).reduce(f32::min)
        };
        assert_eq!(dots(&rt), Some(0.0));
        let band = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(SPACE_BAND));
        let [x, y, w, h] = band.expect("drawn").rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(0.1);
        rt.frame(1.0);
        assert_eq!(dots(&rt), Some(1.0));
    }
}
