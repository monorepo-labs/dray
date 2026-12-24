use rune::{El, Tx, col, row, text};
use ui_base::kit::{Button, Look, Size, spinner};
use ui_base::{App, fade, icons::dray, icons::lucide, type_};

use super::scan::{Found, LOCAL, Project, plural, total};
use super::{Import, Peer, pick_from, pick_onto, run, toggle};
use crate::rows::{body, card, card_row, heading, icon_tile, pick_mark, pickable, quiet, row_title, section};
use crate::{Os, os};

/// The Import button, beside the tab's title.
pub fn header(app: &App) -> El {
    let blank = Import::default();
    let my = app.part::<Import>().unwrap_or(&blank);
    let look = app.look();
    let count = my.picked_sessions();
    let label = if count > 1 {
        format!("Import {count}")
    } else {
        "Import".into()
    };
    let mut button = Button::new("import/go")
        .label(label)
        .name("Import")
        .size(Size::Sm)
        .disabled(my.page.busy || count == 0);
    if my.page.busy {
        button = button.leading(spinner(14.0, look.c.button_primary_foreground));
    } else if my.page.done {
        button = button.icon(&lucide::CHECK);
    }
    button.build(look).on_press(|app: &mut App, _: &mut Tx| run(app))
}

/// The tab's body.
pub fn draw(app: &App) -> El {
    let look = app.look();
    let blank = Import::default();
    let my = app.part::<Import>().unwrap_or(&blank);
    let page = &my.page;
    let here = Peer {
        id: LOCAL.into(),
        // `serverName(LOCAL)`.
        name: if os(app) == Os::Mac { "This Mac" } else { "This machine" }.into(),
        kind: None,
    };
    let machines: Vec<&Peer> = [&here].into_iter().chain(&my.peers).collect();
    let counted = machines.iter().all(|m| page.found.contains_key(&m.id));
    let (from, onto) = my.pair();

    let mut listed = col().w_full().gap(4.0).child(projects(look, my));
    if !page.missing.is_empty()
        && let Some(m) = machines.iter().find(|m| m.id == onto)
    {
        let line = format!("Not on {}: {}", m.name, page.missing.join(", "));
        listed = listed.child(quiet(look, line).px(4.0).pt(4.0));
    }
    if let Some(e) = &page.error {
        listed = listed.child(quiet(look, e.as_str()).color(look.c.destructive).px(4.0).pt(4.0));
    }

    let refreshing = |on: bool| on.then(|| spinner(14.0, look.c.muted_foreground).mr(4.0));
    let list = |side, picked: &str, pick, counts| {
        let row = |m: &&Peer| machine(look, my, m, side, m.id == picked, pick, counts);
        card(look, machines.iter().map(row))
    };
    body([
        section(
            heading(look, "From"),
            refreshing(page.waiting > 0 && counted),
            list("from", &from, pick_from as Pick, true),
        ),
        section(
            heading(look, "Projects"),
            refreshing(page.scanning && page.projects.is_some()),
            listed,
        ),
        section(
            heading(look, "Onto"),
            None,
            list("onto", &onto, pick_onto as Pick, false),
        ),
    ])
}

type Pick = fn(&mut App, &str);

fn machine(look: &Look, my: &Import, m: &Peer, side: &str, on: bool, pick: Pick, counts: bool) -> El {
    let glyph = match m.kind.as_deref() {
        _ if m.id == LOCAL => &dray::LAPTOP,
        Some("mac") => &dray::MAC,
        Some("linux") => &dray::LINUX,
        Some("windows") => &dray::WINDOWS,
        Some("boat") => &dray::BOAT,
        Some("cloud") => &dray::CLOUD,
        _ => &dray::SERVERS,
    };
    let said = counts.then(|| match my.page.found.get(&m.id) {
        None => String::new(),
        Some(Found::Old) => "Needs update".into(),
        Some(Found::Counted { sessions: 0, .. }) => "No sessions".into(),
        Some(Found::Counted { projects, sessions }) => total(*projects, *sessions),
    });
    let detail = said.as_ref().map(|said| match said.as_str() {
        "" => row()
            .h(12.0)
            .items_center()
            .child(spinner(12.0, look.c.muted_foreground)),
        said => quiet(look, said),
    });
    let name = [m.name.as_str(), said.as_deref().unwrap_or_default()].join(" ");
    let id = m.id.clone();
    let inner = card_row(
        icon_tile(look, glyph, !on),
        row_title(look, &m.name, !on),
        detail,
        [pick_mark(look, on)],
    );
    let act = (!my.page.busy).then_some(move |app: &mut App, _: &mut Tx| pick(app, &id));
    pickable(
        look,
        format!("import/{side}/{}", m.id),
        "radio",
        name.trim(),
        on,
        act,
        inner,
    )
}

fn projects(look: &Look, my: &Import) -> El {
    let alone = |title: El| {
        let tile = icon_tile(look, &dray::FOLDER, true);
        card(look, [card_row(tile, title, None, [])])
    };
    match my.page.projects.as_deref() {
        None => alone(spinner(14.0, look.c.muted_foreground)),
        Some([]) => alone(row_title(look, "No sessions to import", true)),
        Some(list) => card(look, list.iter().map(|p| project(look, my, p))),
    }
}

fn project(look: &Look, my: &Import, p: &Project) -> El {
    let on = my.page.picked.contains(&p.path);
    let agents = p
        .agents
        .iter()
        .map(|a| agent_mark(look, &a.harness).help(format!("{} · {}", agent_label(&a.harness), a.count)));
    let inner = card_row(
        icon_tile(look, &dray::FOLDER, !on),
        row()
            .min_w(0.0)
            .child(row_title(look, &p.name, !on).help(p.path.clone())),
        Some(quiet(look, plural(p.sessions(), "session"))),
        [row().gap(8.0).items_center().children(agents), pick_mark(look, on)],
    );
    let name = format!("{} {}", p.name, plural(p.sessions(), "session"));
    let path = p.path.clone();
    let act = (!my.page.busy).then_some(move |app: &mut App, _: &mut Tx| toggle(app, &path));
    pickable(
        look,
        format!("import/project/{}", p.path),
        "checkbox",
        &name,
        on,
        act,
        inner,
    )
}

/// An agent named as the reader knows it: `AGENT_LABELS`.
fn agent_label(harness: &str) -> &str {
    match harness {
        "claude_code" => "Claude Code",
        "codex" => "Codex",
        "grok" => "Grok Build",
        "opencode" => "OpenCode",
        "antigravity" => "Antigravity",
        other => other.strip_prefix("acp:").unwrap_or(other),
    }
}

/// An agent's first letter on a tile, as React marks one with no logo. The
/// `icons` job owes the logos themselves.
fn agent_mark(look: &Look, harness: &str) -> El {
    let ink = look.c.muted_foreground;
    let first = agent_label(harness)
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    row().size(14.0, 14.0).center().radius(4.0).fill(fade(ink, 0.15)).child(
        text(first)
            .font(rune::TextStyle {
                size: 9.0,
                line_height: 9.0,
                ..type_::semibold(type_::TINY)
            })
            .color(ink),
    )
}
