//! Tells the reader when a pull request becomes ready to merge (`usePrReady.ts`).
//!
//! Raised wherever the reader is, which no other card is: nothing on screen
//! says it happened, so being on the pull request is not having noticed.

use std::collections::HashMap;

use rune::Tx;
use ui_base::{App, Notice, NoticeKind, Sound};

use crate::{gate, push, sound};

/// What each session's pull request last said.
#[derive(Default)]
struct WasReady(HashMap<String, bool>);

/// Takes one read of the marks, and raises a card for each that turned ready.
pub fn read(app: &mut App, observed: &[(String, Option<bool>)], tx: &mut Tx) {
    let was = std::mem::take(&mut app.part_mut::<WasReady>().0);
    let (next, became) = ready_transitions(&was, observed);
    app.part_mut::<WasReady>().0 = next;
    for session in became {
        if !gate::can_announce(app, &session, Some(NoticeKind::Pr)) {
            continue;
        }
        gate::unless_viewed(app, &session, |app, _| sound::play(app, Sound::Notification));
        push(app, Notice::new(session, NoticeKind::Pr, "Ready to merge"), tx);
    }
}

/// One step of "which have just become ready" (`readyTransitions` in `lib/pr.ts`).
///
/// A session seen for the first time is recorded and says nothing, since one
/// that turned green a moment ago reads the same as one green for a week. One
/// no longer observed is forgotten. `None` keeps the last real answer: a merge
/// sends every other open pull request there for a while, and writing it down as
/// a no would announce them all when they settle back.
fn ready_transitions(
    was: &HashMap<String, bool>,
    observed: &[(String, Option<bool>)],
) -> (HashMap<String, bool>, Vec<String>) {
    let mut next = HashMap::new();
    let mut became = Vec::new();
    for (session, ready) in observed {
        let last = was.get(session).copied();
        let Some(now) = ready.or(last) else { continue };
        next.insert(session.clone(), now);
        if *ready == Some(true) && last == Some(false) {
            became.push(session.clone());
        }
    }
    (next, became)
}

/// `pr.test.ts`'s `readyTransitions`, case for case.
#[cfg(test)]
mod tests {
    use super::*;

    type Was = HashMap<String, bool>;

    fn step(was: &Was, observed: &[(&str, Option<bool>)]) -> (Was, Vec<String>) {
        let observed: Vec<_> = observed.iter().map(|(s, r)| (s.to_string(), *r)).collect();
        ready_transitions(was, &observed)
    }

    fn was(ready: bool) -> Was {
        HashMap::from([("a".to_string(), ready)])
    }

    const NONE: [&str; 0] = [];

    #[test]
    fn records_a_first_sighting_without_announcing_it() {
        let (next, became) = step(&Was::new(), &[("a", Some(true)), ("b", Some(false))]);
        assert_eq!(became, NONE);
        assert_eq!((next["a"], next["b"]), (true, false));
    }

    #[test]
    fn announces_the_change_out_of_not_ready_once() {
        let (next, became) = step(&was(false), &[("a", Some(true))]);
        assert_eq!(became, ["a"]);
        assert_eq!(step(&next, &[("a", Some(true))]).1, NONE);
    }

    #[test]
    fn announces_again_after_it_stops_being_ready() {
        let (next, _) = step(&was(false), &[("a", Some(true))]);
        let (next, became) = step(&next, &[("a", Some(false))]);
        assert_eq!(became, NONE);
        assert_eq!(step(&next, &[("a", Some(true))]).1, ["a"]);
    }

    #[test]
    fn forgets_a_session_that_stopped_being_watched() {
        let (next, _) = step(&was(false), &[("a", Some(false))]);
        let (next, _) = step(&next, &[]);
        assert_eq!(step(&next, &[("a", Some(true))]).1, NONE);
    }

    #[test]
    fn holds_the_last_answer_while_github_works_it_out() {
        let (next, _) = step(&Was::new(), &[("a", Some(true))]);
        let (next, became) = step(&next, &[("a", None)]);
        assert_eq!(became, NONE);
        assert!(next["a"]);
        assert_eq!(step(&next, &[("a", Some(true))]).1, NONE);
    }

    #[test]
    fn still_announces_one_that_was_blocked_before_it_went_unknown() {
        let (next, _) = step(&Was::new(), &[("a", Some(false))]);
        let (next, _) = step(&next, &[("a", None)]);
        assert!(!next["a"]);
        assert_eq!(step(&next, &[("a", Some(true))]).1, ["a"]);
    }

    #[test]
    fn records_nothing_for_a_session_whose_first_reading_is_unknown() {
        let (next, became) = step(&Was::new(), &[("a", None)]);
        assert_eq!(became, NONE);
        assert!(next.is_empty());
        assert_eq!(step(&next, &[("a", Some(true))]).1, NONE);
    }
}
