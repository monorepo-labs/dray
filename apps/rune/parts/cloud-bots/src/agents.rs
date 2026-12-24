//! What a cloud machine's agents start on, as `lib/model.ts` and
//! `lib/permission.ts` have it. The pickers will want the same table; take
//! theirs once they have it.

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

/// What an agent's first chat runs on. Empty where its own settings choose.
pub fn default_model(agent: SignInAgent) -> &'static str {
    match agent {
        SignInAgent::Claude => "opus",
        SignInAgent::Codex => "gpt-6.2-sol",
        SignInAgent::Grok => "grok-4.7",
        SignInAgent::Antigravity => "gemini-4-hydrogen",
        _ => "",
    }
}

/// The stance a chat asked for on Auto gets. pi has none but Bypass.
pub fn stance(agent: SignInAgent) -> &'static str {
    match agent {
        SignInAgent::Pi => "bypassPermissions",
        _ => "auto",
    }
}

/// The model a new chat starts on: the agent's default where the machine
/// serves it, else its first (`usableModel`).
pub fn usable_model(models: &[String], default: &str) -> String {
    if models.is_empty() || default.is_empty() || models.iter().any(|m| m == default) {
        return default.into();
    }
    models[0].clone()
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

    #[test]
    fn a_default_the_machine_does_not_serve_gives_way_to_its_first() {
        let models = ["a".to_string(), "b".to_string()];
        assert_eq!(usable_model(&models, "b"), "b");
        assert_eq!(usable_model(&models, "gone"), "a");
        // Nothing listed says nothing, and an agent that picks for itself still does.
        assert_eq!(usable_model(&[], "gone"), "gone");
        assert_eq!(usable_model(&models, ""), "");
    }
}
