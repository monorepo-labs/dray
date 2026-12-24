//! What arriving at or leaving a full-width view does to the right panel
//! (`lib/sidebarAuto.ts`).

use ui_base::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelMove {
    Hide,
    Restore,
}

pub struct Moving {
    pub from: View,
    pub to: View,
    /// Another row came on screen in the same move.
    pub row_moved: bool,
    pub enabled: bool,
    pub open: bool,
    /// Leaving Chat is what closed this row's panel.
    pub claimed: bool,
}

/// Every view but Chat wants the width, so a move between two of them is
/// neither arriving nor leaving, and a panel opened beside one stays put. A
/// row reached already on Diff, panel open, is the reader returning to it.
pub fn panel_move(m: Moving) -> Option<PanelMove> {
    if m.to == View::Chat {
        return m.claimed.then_some(PanelMove::Restore);
    }
    (m.enabled && m.open && m.from == View::Chat && !m.row_moved).then_some(PanelMove::Hide)
}

#[cfg(test)]
mod tests {
    use super::*;
    use View::*;

    const ARRIVE: Moving = Moving {
        from: Chat,
        to: Browser,
        row_moved: false,
        enabled: true,
        open: true,
        claimed: false,
    };

    #[test]
    fn hides_on_arriving_at_the_browser_and_gives_it_back_off_it() {
        assert_eq!(panel_move(ARRIVE), Some(PanelMove::Hide));
        let leave = Moving {
            from: Browser,
            to: Chat,
            claimed: true,
            ..ARRIVE
        };
        assert_eq!(panel_move(leave), Some(PanelMove::Restore));
    }

    #[test]
    fn hides_on_arriving_at_diff_or_files_too() {
        assert_eq!(panel_move(Moving { to: Changes, ..ARRIVE }), Some(PanelMove::Hide));
        assert_eq!(panel_move(Moving { to: Files, ..ARRIVE }), Some(PanelMove::Hide));
        let leave = Moving {
            from: Files,
            to: Chat,
            claimed: true,
            ..ARRIVE
        };
        assert_eq!(panel_move(leave), Some(PanelMove::Restore));
    }

    #[test]
    fn leaves_a_panel_opened_beside_the_page_alone() {
        assert_eq!(
            panel_move(Moving {
                from: Browser,
                ..ARRIVE
            }),
            None
        );
    }

    #[test]
    fn does_nothing_on_a_move_between_two_views_off_chat() {
        let shut = Moving {
            from: Changes,
            to: Files,
            open: false,
            claimed: true,
            ..ARRIVE
        };
        assert_eq!(panel_move(shut), None);
        assert_eq!(
            panel_move(Moving {
                from: Changes,
                to: Files,
                ..ARRIVE
            }),
            None
        );
    }

    #[test]
    fn does_not_hide_on_a_session_switch() {
        assert_eq!(
            panel_move(Moving {
                row_moved: true,
                ..ARRIVE
            }),
            None
        );
    }

    #[test]
    fn restores_only_its_own_claim() {
        assert_eq!(
            panel_move(Moving {
                from: Browser,
                to: Chat,
                ..ARRIVE
            }),
            None
        );
        assert_eq!(
            panel_move(Moving {
                claimed: true,
                open: false,
                ..ARRIVE
            }),
            None
        );
    }

    #[test]
    fn gives_back_a_claim_when_its_session_is_reached_on_another_view() {
        let back = Moving {
            from: Browser,
            to: Chat,
            row_moved: true,
            claimed: true,
            ..ARRIVE
        };
        assert_eq!(panel_move(back), Some(PanelMove::Restore));
    }

    #[test]
    fn does_not_hide_when_the_setting_is_off() {
        assert_eq!(
            panel_move(Moving {
                enabled: false,
                ..ARRIVE
            }),
            None
        );
    }
}
