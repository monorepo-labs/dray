//! What a split is, for whoever reads or changes one: the grid of tasks side by
//! side, the cards a tab is dragged out into, and both drags that make them
//! (`splitPanes.ts`, `dragSession.ts`, and what `App.tsx` does with `groups.ts`).
//!
//! The `splits` part draws them. The sidebar drags its rows with [`session::grip`];
//! the tab row folds its tabs with [`row::fold`], draws a group's with
//! [`tab::members`] and hands one dragged off it to [`row::over`] and [`row::split_out`].

pub mod groups;
pub mod panes;
pub mod row;
pub mod session;
mod space;
pub mod tab;
#[cfg(test)]
mod tests;

use rune::Live;
use std::cell::RefCell;
use std::collections::HashMap;

use ui_base::App;

/// Everything held of splits. The grid's own groups are the preference
/// [`ui_base::store::split::GROUPS_KEY`].
#[derive(Default)]
pub struct Splits {
    pub panes: panes::Panes,
    /// A task in hand, from its row or its pane's header.
    pub held: Option<session::Held>,
    /// The task just let go, until the next frame.
    pub dropped: Option<String>,
    /// Where each pane a task can be dropped on was last drawn.
    pub(crate) targets: RefCell<HashMap<String, Live<[f32; 4]>>>,
    pub(crate) tabs: tab::Drags,
}

/// The state, once anything has made some.
pub fn of(app: &App) -> Option<&Splits> {
    app.part::<Splits>()
}
