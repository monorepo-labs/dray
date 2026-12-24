//! Sends to one session go one at a time, in the order they were typed
//! (`lib/sendLine.ts`). Sent beside one carrying a screenshot a later prompt
//! would arrive first, and beside the one starting the task it would reach a
//! server that has no such task yet (#2399).

use std::collections::{HashMap, VecDeque};

/// The sends still out, by session, and those waiting behind each.
pub struct Line<T>(HashMap<String, VecDeque<T>>);

impl<T> Default for Line<T> {
    fn default() -> Self {
        Line(HashMap::new())
    }
}

impl<T> Line<T> {
    /// Gives `send` back where nothing is out ahead of it, which puts it out.
    /// Else it waits for [`Line::leave`] to hand it on.
    pub fn join(&mut self, session: &str, send: T) -> Option<T> {
        match self.0.get_mut(session) {
            Some(behind) => {
                behind.push_back(send);
                None
            }
            None => {
                self.0.insert(session.into(), VecDeque::new());
                Some(send)
            }
        }
    }

    /// The send ahead has its answer: the one whose turn it now is.
    pub fn leave(&mut self, session: &str) -> Option<T> {
        let next = self.0.get_mut(session)?.pop_front();
        if next.is_none() {
            self.0.remove(session);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sendLine.test.ts`: in the order they were typed, each session on its own.
    #[test]
    fn sends_to_one_session_go_one_at_a_time() {
        let mut line = Line::default();
        assert_eq!(line.join("a", "first"), Some("first"));
        assert_eq!(line.join("a", "second"), None);
        assert_eq!(line.join("a", "third"), None);
        assert_eq!(line.join("b", "other"), Some("other"));
        assert_eq!(line.leave("a"), Some("second"));
        assert_eq!(line.leave("a"), Some("third"));
        assert_eq!(line.leave("a"), None);
        assert_eq!(line.join("a", "again"), Some("again"));
    }
}
