//! `lib/typing.ts`: telling a chat's server its reader is typing.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The server holds a note 30s; renewing at most this often makes a burst of
/// keys one call and keeps a pause to think inside the lease.
pub const RENEW: Duration = Duration::from_secs(15);

/// When each chat's server was last told.
#[derive(Default)]
pub struct Typing(HashMap<String, Instant>);

impl Typing {
    /// Whether `session` is due a `note_typing` at `now`, and records it if so.
    pub fn due(&mut self, session: &str, now: Instant) -> bool {
        let fresh = self
            .0
            .get(session)
            .is_some_and(|at| now.saturating_duration_since(*at) < RENEW);
        if !fresh {
            self.0.insert(session.to_owned(), now);
        }
        !fresh
    }
}

/// `lib/typing.test.ts`, case for case.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_one_note_for_a_burst_of_keys_then_renews_before_the_lease_ends() {
        let (mut typing, start) = (Typing::default(), Instant::now());
        assert!(typing.due("a", start));
        assert!(!typing.due("a", start + Duration::from_millis(500)));
        assert!(!typing.due("a", start + RENEW - Duration::from_millis(1)));
        assert!(typing.due("a", start + RENEW));
        assert!(RENEW < Duration::from_secs(30));
    }

    #[test]
    fn keeps_each_chats_note_apart() {
        let (mut typing, start) = (Typing::default(), Instant::now());
        assert!(typing.due("a", start));
        assert!(typing.due("b", start));
        assert!(!typing.due("a", start + Duration::from_millis(1)));
    }
}
