//! What a tab puts beside the page's title, handed up while it is drawn.
//!
//! The state behind such a control is the tab's own, so the tab draws it and
//! whoever draws the heading collects it. React does this with a portal and
//! two contexts; here a tab's body is drawn inside [`with_heading`].

use std::cell::RefCell;

use rune::El;

/// What the body drawn asked of the heading above it.
#[derive(Default)]
pub struct Heading {
    /// Drawn in the title's own row, before it: a way back.
    pub leads: Vec<El>,
    /// Drawn in that row, after the title.
    pub actions: Vec<El>,
    /// The body draws its own title: the page's is left out.
    pub own_title: bool,
}

thread_local! {
    /// One per [`with_heading`] running, innermost last: a dialog's body inside
    /// a tab's gives its actions to the dialog.
    static OPEN: RefCell<Vec<Heading>> = const { RefCell::new(Vec::new()) };
}

/// Draws a tab's body and collects what it puts in the heading. The body must
/// be built by the time `draw` returns, so not behind a `memo` or a virtual row.
pub fn with_heading<T>(draw: impl FnOnce() -> T) -> (T, Heading) {
    /// Takes the entry off even where `draw` panics, or the next frame's would be read as nested.
    struct Entry;
    impl Drop for Entry {
        fn drop(&mut self) {
            OPEN.with_borrow_mut(Vec::pop);
        }
    }
    OPEN.with_borrow_mut(|open| open.push(Heading::default()));
    let entry = Entry;
    let body = draw();
    let heading = OPEN.with_borrow_mut(|open| open.last_mut().map(std::mem::take).unwrap_or_default());
    drop(entry);
    (body, heading)
}

/// Draws `e` in the page's heading row. Nowhere at all outside a [`with_heading`].
pub fn header_action(e: El) {
    OPEN.with_borrow_mut(|open| {
        if let Some(heading) = open.last_mut() {
            heading.actions.push(e);
        }
    });
}

/// [`header_action`], ahead of the title: Agents' way back from a profile.
pub fn header_lead(e: El) {
    OPEN.with_borrow_mut(|open| {
        if let Some(heading) = open.last_mut() {
            heading.leads.push(e);
        }
    });
}

/// Hides the page's own title while `own` holds: Cloud's project pages lead
/// with a way back and the project's name.
pub fn own_title(own: bool) {
    OPEN.with_borrow_mut(|open| {
        if let Some(heading) = open.last_mut() {
            heading.own_title = own;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_hands_up_its_action_and_its_title() {
        let (body, heading) = with_heading(|| {
            header_lead(rune::el());
            header_action(rune::el());
            header_action(rune::el());
            own_title(true);
            7
        });
        assert_eq!((body, heading.leads.len(), heading.actions.len()), (7, 1, 2));
        assert!(heading.own_title);
    }

    #[test]
    fn a_body_that_asks_for_nothing_leaves_the_heading_alone() {
        with_heading(|| header_action(rune::el()));
        let ((), heading) = with_heading(|| ());
        assert!(heading.actions.is_empty() && !heading.own_title);
    }

    #[test]
    fn an_action_goes_to_the_nearest_heading() {
        let ((_, inner), outer) = with_heading(|| with_heading(|| header_action(rune::el())));
        assert_eq!((inner.actions.len(), outer.actions.len()), (1, 0));
    }

    #[test]
    fn with_no_heading_to_go_to_an_action_draws_nowhere() {
        header_action(rune::el());
        own_title(true);
        let ((), heading) = with_heading(|| ());
        assert!(heading.actions.is_empty() && !heading.own_title);
    }

    #[test]
    fn a_body_that_panics_takes_its_heading_with_it() {
        let _ = std::panic::catch_unwind(|| with_heading(|| panic!("a tab broke")));
        header_action(rune::el());
        assert!(OPEN.with_borrow(Vec::is_empty));
    }
}
