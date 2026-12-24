use rune::{Color, El, icon};
use ui_base::cloud::SignInAgent;
use ui_base::icons::{AgentIcon, dray};

/// `agent`'s mark in its brand's colours, `size` points square, in `ink` where
/// it has none. GitHub is a sign-in here and no agent.
pub fn mark(agent: SignInAgent, size: f32, ink: Color) -> El {
    match agent.harness() {
        Some(harness) => AgentIcon::new(harness).brand().el(size, ink),
        None => icon(&dray::GIT_HUB, size).color(ink),
    }
}
