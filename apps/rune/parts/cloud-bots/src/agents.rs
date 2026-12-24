//! The agents a cloud machine can be signed in to.

use ui_base::cloud::{Server, SignInAgent, older_than, since};

/// Every agent past Claude Code and Codex, in the picker's order: what Add
/// agent offers.
pub const MORE: [SignInAgent; 6] = [
    SignInAgent::Pi,
    SignInAgent::Omp,
    SignInAgent::Fx,
    SignInAgent::Grok,
    SignInAgent::Opencode,
    SignInAgent::Antigravity,
];

/// The agents, in the picker's order.
pub fn all() -> impl Iterator<Item = SignInAgent> {
    [SignInAgent::Claude, SignInAgent::Codex].into_iter().chain(MORE)
}

/// What Add agent offers on `machine`. One older than omp's release refuses it
/// as no agent, which reads as a failure, not an update to take.
pub fn more_on(machine: Option<&Server>) -> Vec<SignInAgent> {
    let old = older_than(machine, since::OMP);
    MORE.into_iter().filter(|a| !(old && *a == SignInAgent::Omp)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omp_is_offered_only_where_the_server_can_sign_it_in() {
        let on = |release: Option<&str>| {
            let machine = Server {
                id: "m1".into(),
                release: release.map(Into::into),
                ..Server::default()
            };
            more_on(Some(&machine)).contains(&SignInAgent::Omp)
        };
        assert!(!on(Some("0.34.9")));
        assert!(!on(Some("0.35.0-beta.1")));
        assert!(on(Some("0.35.0")));
        assert!(on(None));
        assert_eq!(more_on(None), MORE);
    }
}
