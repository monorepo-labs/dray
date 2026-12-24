use dray_core::github::{self, PrChecksState, PrMarkState};
use rune::{Color, El, Icon, LoopSpec, TextStyle, text};
use ui_theme::{Theme, type_};

use crate::{lucide, named};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum State {
    Merged,
    Closed,
    Draft,
    Open,
}

/// What a pull request's glyph says, in one place, so the panel's header and
/// the sidebar's row can't drift apart (`PrStateIcon.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrMark {
    state: State,
    failing: bool,
}

impl PrMark {
    /// `checks` is the sidebar's; a panel that shows them itself passes `None`.
    pub fn new(state: &str, draft: bool, checks: Option<PrChecksState>) -> Self {
        let state = match state {
            "MERGED" => State::Merged,
            "CLOSED" => State::Closed,
            _ if draft => State::Draft,
            _ => State::Open,
        };
        // A merged or closed one's checks are history.
        let failing = checks == Some(PrChecksState::Failing) && matches!(state, State::Open | State::Draft);
        Self { state, failing }
    }

    /// A list's own small record of one.
    pub fn of(mark: &github::PrMark) -> Self {
        let state = match mark.state {
            PrMarkState::Open => "OPEN",
            PrMarkState::Merged => "MERGED",
        };
        Self::new(state, mark.is_draft, Some(mark.checks_state))
    }

    /// The state's glyph.
    pub fn glyph(self) -> &'static Icon {
        match self.state {
            State::Merged => &lucide::GIT_MERGE,
            State::Closed => &lucide::GIT_PULL_REQUEST_CLOSED,
            State::Draft => &lucide::GIT_PULL_REQUEST_DRAFT,
            State::Open => &lucide::GIT_PULL_REQUEST,
        }
    }

    fn tone(self, look: &Theme) -> Color {
        match self.state {
            State::Merged => look.c.accent_merged,
            State::Closed => look.c.destructive,
            State::Draft => look.c.muted_foreground,
            State::Open => look.c.accent_add,
        }
    }

    /// The glyph's colour: the state's, or red where its checks fail.
    pub fn ink(self, look: &Theme) -> Color {
        if self.failing {
            look.c.destructive
        } else {
            self.tone(look)
        }
    }

    fn word_of(self) -> &'static str {
        match self.state {
            State::Merged => "Merged",
            State::Closed => "Closed",
            State::Draft => "Draft",
            State::Open => "Open",
        }
    }

    /// The word the glyph stands for. It says a failure too, since red against
    /// green is the difference this palette can least afford to lean on.
    pub fn label(self) -> String {
        let word = self.word_of();
        if self.failing {
            format!("{word}, checks failing")
        } else {
            word.into()
        }
    }

    /// The glyph, 14px in every place but the few that say. `stroke` is its line
    /// width in lucide's 24-unit box: 2, and less in the sidebar.
    pub fn icon(self, look: &Theme, size: f32, stroke: f32) -> El {
        named(self.glyph(), size, self.ink(look), self.label()).icon_stroke_scale(stroke / 2.0)
    }

    /// The state as a word in its own colour, checks aside.
    pub fn word(self, look: &Theme, font: TextStyle) -> El {
        text(self.word_of()).font(type_::medium(font)).color(self.tone(look))
    }
}

/// Checks still going, drawn in the pull request's place while they are: a
/// dashed ring, once round in 3s. Turns under reduced motion too, as React's does.
pub fn checks_running(look: &Theme, size: f32) -> El {
    named(&lucide::CIRCLE_DASHED, size, look.c.accent_command, "Checks running")
        // React's is 0.75. A turning glyph is smoothed, which costs a line this
        // thin its ink, so it is a little wider here.
        .icon_stroke_scale(0.9)
        .looping(LoopSpec::rotation(3.0).essential(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_open_or_draft_one_reddens_on_failing_checks() {
        let look = Theme::new(ui_theme::Palette::Default, true, false);
        let of = |state, draft| PrMark::new(state, draft, Some(PrChecksState::Failing));
        for (mark, label, ink) in [
            (of("OPEN", false), "Open, checks failing", look.c.destructive),
            (of("OPEN", true), "Draft, checks failing", look.c.destructive),
            (of("MERGED", false), "Merged", look.c.accent_merged),
            (of("CLOSED", true), "Closed", look.c.destructive),
        ] {
            assert_eq!((mark.label().as_str(), mark.ink(&look)), (label, ink));
        }
    }

    #[test]
    fn checks_that_do_not_fail_change_nothing() {
        let look = Theme::new(ui_theme::Palette::Default, false, false);
        for checks in [None, Some(PrChecksState::Clear), Some(PrChecksState::Running)] {
            let open = PrMark::new("OPEN", false, checks);
            assert_eq!((open.label().as_str(), open.ink(&look)), ("Open", look.c.accent_add));
            let draft = PrMark::new("OPEN", true, checks);
            assert_eq!(
                (draft.label().as_str(), draft.ink(&look)),
                ("Draft", look.c.muted_foreground)
            );
        }
    }
}
