//! Whose mark each row and dialog wears.

use rune::{El, Icon, icon, row, text};
use ui_base::cloud::{LOCAL, SignInAgent, provider_of};
use ui_base::dray_core::harness::Harness;
use ui_base::icons::{AgentIcon, ServerKind, dray, kind_glyph, sandbox_icon};
use ui_base::{App, type_};

use crate::agents::AcpAgent;

/// An agent's mark in its brand's colours, or GitHub's.
pub fn agent(app: &App, agent: SignInAgent, size: f32) -> El {
    let ink = app.look().c.foreground;
    match agent.harness() {
        Some(harness) => AgentIcon::new(harness).brand().el(size, ink),
        None => icon(&dray::GIT_HUB, size).color(ink),
    }
}

/// A dialog's title with its mark before it, clear of the cross.
pub fn titled(app: &App, mark: El, title: String) -> El {
    let title = text(title)
        .font(type_::medium(type_::UI))
        .color(app.look().var("--popover-foreground"))
        .wrap()
        .shrink();
    row().items_center().gap(8.0).pr(24.0).child(mark).child(title)
}

/// An added agent's: the registry's icon as a mask, else its first letter on a tile.
pub fn acp_agent(app: &App, agent: &AcpAgent, size: f32) -> El {
    // Which one it is only shows where it has no name, and this one has.
    AgentIcon::new(Harness::Acp(""))
        .added(Some(&agent.label), agent.icon.as_deref())
        .el(size, app.look().c.foreground)
}

/// A sandbox provider's mark, by its id or an account's.
pub fn sandbox(app: &App, id: &str, size: f32) -> El {
    let (look, provider) = (app.look(), provider_of(id));
    let name = app.cloud.provider_label(provider);
    sandbox_icon(look, provider, &name, None, size, look.c.foreground)
}

/// A machine's, by what it runs. The laptop is this one.
pub fn server(app: &App, id: &str) -> &'static Icon {
    let kind = app.cloud.server(id).map(|s| ServerKind::from_wire(&s.kind));
    if id == LOCAL { &dray::LAPTOP } else { kind_glyph(kind) }
}
