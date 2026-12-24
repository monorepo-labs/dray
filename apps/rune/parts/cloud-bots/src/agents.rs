//! The agents a cloud machine can sign in, as `lib/cloudBots.ts`, `lib/model.ts`
//! and `lib/permission.ts` list them. The pickers and the `cloud` crate will
//! want the same table; take theirs once one of them has it.

use crate::machines::Machine;
use crate::marks;

/// A sign-in on a machine: an agent's own login, or GitHub's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// What the server calls it: `claude`, where the harness is `claude_code`.
    pub id: &'static str,
    pub label: &'static str,
    /// The agent behind it, `None` for GitHub.
    pub agent: Option<Agent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agent {
    pub harness: &'static str,
    /// What its first chat runs on. Empty where its own settings choose.
    pub model: &'static str,
    /// The stance a chat asked for on Auto gets.
    pub stance: &'static str,
}

const fn agent(
    id: &'static str,
    harness: &'static str,
    label: &'static str,
    model: &'static str,
    stance: &'static str,
) -> SignIn {
    let agent = Some(Agent { harness, model, stance });
    SignIn { id, label, agent }
}

pub const CLAUDE: SignIn = agent("claude", "claude_code", "Claude Code", "opus", "auto");
pub const CODEX: SignIn = agent("codex", "codex", "Codex", "gpt-6.2-sol", "auto");
pub const GITHUB: SignIn = SignIn {
    id: "gh",
    label: "GitHub",
    agent: None,
};

/// Every agent past those two, in the picker's order: what Add agent offers.
pub const MORE: [SignIn; 6] = [
    // pi has no stance but Bypass.
    agent("pi", "pi", "pi", "", "bypassPermissions"),
    agent("omp", "omp", "omp", "", "auto"),
    agent("fx", "fx", "fx", "", "auto"),
    agent("grok", "grok", "Grok Build", "grok-4.7", "auto"),
    agent("opencode", "opencode", "OpenCode", "", "auto"),
    agent("antigravity", "antigravity", "Antigravity", "gemini-4-hydrogen", "auto"),
];

/// The agents, in the picker's order.
pub fn all() -> impl Iterator<Item = SignIn> {
    [CLAUDE, CODEX].into_iter().chain(MORE)
}

impl SignIn {
    /// Its mark, in its brand's colours, `size` points square.
    pub fn mark(&self, size: f32, ink: rune::Color) -> rune::El {
        marks::mark(self.id, size, ink)
    }

    /// [`SignIn::mark`] in a menu, where a lit row draws every part of it in `lit`.
    pub fn menu_mark(&self, size: f32, ink: rune::Color, lit: rune::Color) -> rune::El {
        marks::menu_mark(self.id, size, ink, lit)
    }
}

/// omp's sign-in shipped in this CLI release (`SINCE.omp`). An older server
/// refuses it as no agent, which reads as a failure, not an update to take.
const OMP_SINCE: &str = "0.35.0";

/// What Add agent offers on `machine`.
pub fn more_on(machine: Option<&Machine>) -> Vec<SignIn> {
    // A machine that has said no release, as a dev build doesn't, is never older.
    let release = machine.and_then(|m| m.release.as_deref());
    let old = release.is_some_and(|r| older(r, OMP_SINCE));
    MORE.into_iter().filter(|a| !(old && a.id == "omp")).collect()
}

/// Whether release `a` came before `b` (`compareVersions`). A pre-release
/// comes before the release it leads to.
fn older(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
        let mut n = core.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
        ([(); 3].map(|()| n.next().unwrap_or(0)), pre.is_none())
    };
    parts(a) < parts(b)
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

    fn on(release: Option<&str>) -> Vec<&'static str> {
        let machine = Machine {
            release: release.map(Into::into),
            ..Machine::default()
        };
        more_on(Some(&machine)).iter().map(|a| a.id).collect()
    }

    #[test]
    fn omp_is_offered_only_where_the_server_can_sign_it_in() {
        assert!(!on(Some("0.34.9")).contains(&"omp"));
        assert!(!on(Some("0.35.0-beta.1")).contains(&"omp"));
        assert!(on(Some("0.35.0")).contains(&"omp"));
        assert!(on(Some("0.100.0")).contains(&"omp"));
        assert!(on(None).contains(&"omp"));
        assert_eq!(more_on(None).len(), 6);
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
