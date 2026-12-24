//! Which permission modes an agent honours (`lib/permission.ts`).
//!
//! `pickers` owns the composer's own copy of this. A part cannot read another
//! part, so it belongs in a shared crate once that one is in.

use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::session::Harness;

use ApprovalPolicy::{Auto, BypassPermissions, Manual, Plan};

/// The stances a menu offers, top down.
pub const MODES: [(ApprovalPolicy, &str); 4] = [
    (BypassPermissions, "Bypass permissions"),
    (Manual, "Ask every time"),
    (Plan, "Plan"),
    (Auto, "Auto"),
];

/// What `harness` can be told, or `None` where it takes every stance.
fn honoured(harness: Harness) -> Option<&'static [ApprovalPolicy]> {
    Some(match harness {
        Harness::Codex | Harness::Fx | Harness::Grok => &[BypassPermissions, Manual, Auto],
        // Its gate is an extension the reader configures on disk.
        Harness::Pi => &[],
        Harness::Omp | Harness::OpenCode | Harness::Antigravity => &[Manual, Auto, Plan, BypassPermissions],
        // Ask and Bypass until its modes are read, which `pickers` does.
        Harness::Acp(_) => &[Manual, BypassPermissions],
        _ => return None,
    })
}

pub fn honours(harness: Harness, mode: ApprovalPolicy) -> bool {
    honoured(harness).is_none_or(|all| all.contains(&mode))
}

/// Whether there is more than one stance to pick between.
pub fn offered(harness: Harness) -> bool {
    MODES.iter().filter(|(mode, _)| honours(harness, *mode)).count() > 1
}

/// The stance `harness` runs when handed `mode`: its own word for it, or what
/// it does in place of one it lacks. Never freer than was asked for where the
/// agent can hold back.
pub fn stance_for(harness: Harness, mode: ApprovalPolicy) -> ApprovalPolicy {
    if honours(harness, mode) {
        return mode;
    }
    match harness {
        Harness::Acp(_) => Manual,
        Harness::Codex | Harness::Fx if mode == Plan => Manual,
        Harness::Codex | Harness::Fx => Auto,
        Harness::Grok if mode == Plan => Manual,
        Harness::OpenCode | Harness::Antigravity => Auto,
        _ => BypassPermissions,
    }
}

/// `lib/permission.test.ts`, bar `taskStance`, which no dialog here asks.
#[cfg(test)]
mod tests {
    use super::*;
    use ApprovalPolicy::DontAsk;

    const STANCES: [ApprovalPolicy; 4] = [Plan, Manual, Auto, BypassPermissions];

    #[test]
    fn offers_every_stance_where_a_harness_takes_every_stance() {
        assert!(STANCES.iter().all(|m| honours(Harness::ClaudeCode, *m)));
        assert!(offered(Harness::ClaudeCode));
    }

    #[test]
    fn hides_plan_on_codex_and_nothing_else() {
        assert!(!honours(Harness::Codex, Plan));
        assert!(honours(Harness::Codex, Manual) && honours(Harness::Codex, Auto));
    }

    #[test]
    fn leaves_pi_nothing_to_pick_between() {
        assert!(!STANCES.iter().any(|m| honours(Harness::Pi, *m)));
        assert!(!offered(Harness::Pi));
    }

    #[test]
    fn keeps_a_stance_the_harness_honours() {
        assert_eq!(stance_for(Harness::ClaudeCode, Plan), Plan);
        assert_eq!(stance_for(Harness::Codex, Manual), Manual);
        assert_eq!(stance_for(Harness::Fx, Manual), Manual);
    }

    #[test]
    fn honours_bypass_on_fx_and_falls_dont_ask_to_auto() {
        assert_eq!(stance_for(Harness::Fx, BypassPermissions), BypassPermissions);
        assert_eq!(stance_for(Harness::Fx, DontAsk), Auto);
    }

    #[test]
    fn never_widens_plan_on_fx() {
        assert!(!honours(Harness::Fx, Plan));
        assert_eq!(stance_for(Harness::Fx, Plan), Manual);
    }

    #[test]
    fn records_pi_as_ungated_whatever_it_inherits() {
        assert!(STANCES.iter().all(|m| stance_for(Harness::Pi, *m) == BypassPermissions));
    }

    #[test]
    fn never_widens_an_inherited_stance_on_a_harness_that_gates() {
        for harness in [Harness::Codex, Harness::Fx, Harness::Grok] {
            assert_eq!(stance_for(harness, Plan), Manual);
        }
        assert_eq!(stance_for(Harness::Codex, DontAsk), Auto);
    }

    #[test]
    fn never_invents_a_restriction_the_spawn_will_not_carry() {
        assert!(
            [Auto, Manual, DontAsk]
                .iter()
                .all(|m| stance_for(Harness::Pi, *m) != Plan)
        );
    }
}
