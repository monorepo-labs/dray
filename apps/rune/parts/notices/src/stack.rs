//! The stack itself (`useNotices.ts`): which cards are up, oldest first.

use std::time::Duration;

use ui_base::Notice;
use ui_base::NoticeKind::{self, *};

use crate::clock::Countdown;

/// How long the card lingers after its work is done, to say so.
pub const CONFIRM: Duration = Duration::from_millis(800);

/// What opening a session answers. `Pr` is left out on purpose: a pull request
/// stays ready whether or not anyone looks at the session.
pub const ANSWERED_BY_OPENING: &[NoticeKind] = &[Completed, Asking, Worktree, WorktreeFailed];

/// How long each kind stays up.
pub const fn stays(kind: NoticeKind) -> Duration {
    Duration::from_millis(match kind {
        Completed | Pr => 10_000,
        Asking | Worktree | WorktreeFailed | IssueFailed => 15_000,
        DraftSaved => 4_000,
    })
}

/// A card's identity: what it is about, and what it says about it.
pub type Key = (String, NoticeKind);

pub fn key(notice: &Notice) -> Key {
    (notice.about.clone(), notice.kind)
}

pub struct Card {
    pub notice: Notice,
    pub clock: Countdown,
    pub hovered: bool,
    /// How many times it has arrived: one moved below another arrives again.
    pub arrivals: u32,
}

#[derive(Default)]
pub struct Stack {
    cards: Vec<Card>,
    /// Cards the reader has answered, on screen only to say so.
    acted: Vec<Key>,
}

impl Stack {
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    pub fn card(&mut self, of: &Key) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| key(&c.notice) == *of)
    }

    pub fn acted(&self, of: &Key) -> bool {
        self.acted.contains(of)
    }

    /// Puts a card up, in place of the one of its kind already there. That one's
    /// clock carries on: React keeps the card mounted, so it is never rewound.
    pub fn push(&mut self, notice: Notice) {
        let of = key(&notice);
        let held = self.cards.iter().position(|c| key(&c.notice) == of);
        let card = match held.map(|at| self.cards.remove(at)) {
            Some(old) => Card {
                notice,
                arrivals: old.arrivals + u32::from(held != Some(self.cards.len())),
                ..old
            },
            None => Card {
                clock: Countdown::new(if self.acted(&of) { CONFIRM } else { stays(of.1) }),
                notice,
                hovered: false,
                arrivals: 0,
            },
        };
        self.cards.push(card);
    }

    /// Takes down `about`'s cards of these kinds, or all of them. Whether there were any.
    pub fn dismiss(&mut self, about: &str, kinds: Option<&[NoticeKind]>) -> bool {
        let before = self.cards.len();
        self.cards
            .retain(|c| c.notice.about != about || kinds.is_some_and(|k| !k.contains(&c.notice.kind)));
        self.cards.len() != before
    }

    pub fn retain(&mut self, keep: impl Fn(&Notice) -> bool) {
        self.cards.retain(|c| keep(&c.notice));
    }

    /// The oldest still waiting on an answer: the top one, and the one the keys act on.
    pub fn next(&self) -> Option<&Notice> {
        self.cards.iter().map(|c| &c.notice).find(|n| !self.acted(&key(n)))
    }

    /// Leaves the card up just long enough to say it is done.
    pub fn mark_acted(&mut self, of: Key) {
        let up: Vec<Key> = self.cards.iter().map(|c| key(&c.notice)).collect();
        self.acted.retain(|k| up.contains(k) && *k != of);
        if let Some(card) = self.card(&of) {
            card.clock = Countdown::new(CONFIRM);
        }
        self.acted.push(of);
    }
}

/// `useNotices.test.ts`, case for case, then what `NoticeStack.tsx` decides.
#[cfg(test)]
mod tests {
    use super::*;

    fn stack(cards: &[(&str, NoticeKind)]) -> Stack {
        let mut stack = Stack::default();
        cards.iter().for_each(|(about, kind)| stack.push(notice(about, *kind)));
        stack
    }

    fn notice(about: &str, kind: NoticeKind) -> Notice {
        Notice::new(about, kind, format!("{kind:?}"))
    }

    fn keys(stack: &Stack) -> Vec<(&str, NoticeKind)> {
        stack
            .cards()
            .iter()
            .map(|c| (c.notice.about.as_str(), c.notice.kind))
            .collect()
    }

    #[test]
    fn holds_one_card_per_session_and_kind_not_one_per_session() {
        assert_eq!(keys(&stack(&[("a", Asking), ("a", Pr)])), [("a", Asking), ("a", Pr)]);
    }

    #[test]
    fn still_replaces_a_card_with_one_of_the_same_kind() {
        assert_eq!(keys(&stack(&[("a", Pr), ("a", Pr)])), [("a", Pr)]);
    }

    #[test]
    fn dismisses_by_kind_without_touching_the_sessions_other_card() {
        let mut stack = stack(&[("a", Completed), ("a", Pr)]);
        stack.dismiss("a", Some(&[Completed]));
        assert_eq!(keys(&stack), [("a", Pr)]);
    }

    #[test]
    fn dismisses_every_kind_when_none_is_named() {
        let mut stack = stack(&[("a", Completed), ("a", Pr), ("b", Pr)]);
        stack.dismiss("a", None);
        assert_eq!(keys(&stack), [("b", Pr)]);
    }

    #[test]
    fn leaves_the_pull_request_card_out_of_what_opening_a_session_answers() {
        let mut stack = stack(&[("a", Completed), ("a", Asking), ("a", Pr)]);
        stack.dismiss("a", Some(ANSWERED_BY_OPENING));
        assert_eq!(keys(&stack), [("a", Pr)]);
    }

    #[test]
    fn counts_a_refused_worktree_removal_as_answered_by_opening_the_session() {
        let mut stack = stack(&[("a", WorktreeFailed)]);
        stack.dismiss("a", Some(ANSWERED_BY_OPENING));
        assert_eq!(keys(&stack), []);
    }

    #[test]
    fn says_when_a_dismissal_finds_nothing() {
        let mut stack = stack(&[("a", Pr)]);
        assert!(!stack.dismiss("a", Some(&[Completed])));
        assert!(!stack.dismiss("b", None));
        assert_eq!(keys(&stack), [("a", Pr)]);
    }

    #[test]
    fn a_newer_card_of_a_kind_goes_last_and_keeps_the_olds_clock() {
        let mut stack = stack(&[("a", Pr), ("b", Pr)]);
        let now = std::time::Instant::now();
        let clock = &mut stack.card(&("a".into(), Pr)).unwrap().clock;
        clock.play(now, || {});
        clock.pause(now + Duration::from_secs(4));
        stack.push(notice("a", Pr));
        assert_eq!(keys(&stack), [("b", Pr), ("a", Pr)]);
        assert_eq!(stack.cards()[1].clock.left(now), Duration::from_secs(6));
    }

    #[test]
    fn an_answered_card_keeps_its_place_and_gives_up_the_keys() {
        let mut stack = stack(&[("a", Worktree), ("b", Completed)]);
        assert_eq!(stack.next().unwrap().about, "a");
        stack.mark_acted(("a".into(), Worktree));
        assert_eq!(keys(&stack), [("a", Worktree), ("b", Completed)]);
        assert_eq!(stack.next().unwrap().about, "b");
        assert_eq!(stack.cards()[0].clock.left(std::time::Instant::now()), CONFIRM);
        stack.dismiss("b", None);
        assert_eq!(stack.next(), None);
    }
}
