//! When the panel moves on its own (`lib/sidebarAuto.ts`).

use ui_base::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Hide,
    Restore,
}

pub struct Change {
    pub from: View,
    pub to: View,
    /// Another session's or group's panel is on screen since the last look.
    pub key_moved: bool,
    pub enabled: bool,
    pub open: bool,
    /// Leaving Chat is what shut this panel.
    pub claimed: bool,
}

/// What reaching or leaving a full-width view does to the panel. Only Chat gives
/// it room, so a move between two of the others is neither. A session reached
/// already on Diff is the reader coming back to it, and hides nothing.
pub fn panel_move(c: Change) -> Option<Move> {
    if c.to == View::Chat {
        return c.claimed.then_some(Move::Restore);
    }
    (c.enabled && c.open && c.from == View::Chat && !c.key_moved).then_some(Move::Hide)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(from: View, to: View) -> Change {
        Change {
            from,
            to,
            key_moved: false,
            enabled: true,
            open: true,
            claimed: false,
        }
    }

    #[test]
    fn hides_on_reaching_a_full_width_view_and_comes_back_off_it() {
        for view in [View::Browser, View::Changes, View::Files] {
            assert_eq!(panel_move(at(View::Chat, view)), Some(Move::Hide));
            let back = Change {
                claimed: true,
                ..at(view, View::Chat)
            };
            assert_eq!(panel_move(back), Some(Move::Restore));
        }
    }

    #[test]
    fn leaves_a_panel_opened_beside_the_page_alone() {
        assert_eq!(panel_move(at(View::Browser, View::Browser)), None);
    }

    #[test]
    fn does_nothing_between_two_views_off_chat() {
        let shut = Change {
            open: false,
            claimed: true,
            ..at(View::Changes, View::Files)
        };
        assert_eq!(panel_move(shut), None);
        assert_eq!(panel_move(at(View::Changes, View::Files)), None);
    }

    #[test]
    fn does_not_hide_on_a_session_switch() {
        let moved = Change {
            key_moved: true,
            ..at(View::Chat, View::Browser)
        };
        assert_eq!(panel_move(moved), None);
    }

    #[test]
    fn restores_only_its_own_claim() {
        assert_eq!(panel_move(at(View::Browser, View::Chat)), None);
        let shut = Change {
            open: false,
            claimed: true,
            ..at(View::Chat, View::Browser)
        };
        assert_eq!(panel_move(shut), None);
    }

    #[test]
    fn gives_back_a_claim_reached_from_another_session() {
        let reached = Change {
            key_moved: true,
            claimed: true,
            ..at(View::Browser, View::Chat)
        };
        assert_eq!(panel_move(reached), Some(Move::Restore));
    }

    #[test]
    fn does_not_hide_when_the_setting_is_off() {
        let off = Change {
            enabled: false,
            ..at(View::Chat, View::Browser)
        };
        assert_eq!(panel_move(off), None);
    }
}
