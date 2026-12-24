use rune::{El, Key, KeyEvent, Tx, col, el, row, text};
use ui_base::cloud::LOCAL;
use ui_base::dray_core::harness::Harness;
use ui_base::icons::{AgentIcon, ServerKind, dray, kind_glyph, lucide};
use ui_base::kit::{Button, Look, Size, spinner};
use ui_base::{App, type_};
use ui_settings_rows::{CardRow, IconTile, Section, Words, card, header_action};

use super::scan::{Found, Project, plural, total};
use super::{Import, ids, machines_moved, pick_from, pick_onto, run, toggle};
use crate::rows::{body, pick_mark, pickable, quiet};

/// The Import button, beside the tab's title.
fn go(look: &Look, my: &Import) -> El {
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
    let ids = ids(&app.cloud);
    let machines: Vec<_> = ids.iter().map(|id| Machine::of(app, id)).collect();
    let counted = ids.iter().all(|id| page.found.contains_key(id));
    let (from, onto) = my.pair(&ids);
    header_action(go(look, my));

    let mut listed = col().w_full().gap(4.0).child(projects(app, my));
    if !page.missing.is_empty() {
        let line = format!("Not on {}: {}", app.cloud.server_name(&onto), page.missing.join(", "));
        listed = listed.child(quiet(look, line).px(4.0).pt(4.0));
    }
    if let Some(e) = &page.error {
        listed = listed.child(quiet(look, e.as_str()).color(look.c.destructive).px(4.0).pt(4.0));
    }

    let refreshing = |on: bool| on.then(|| spinner(14.0, look.c.muted_foreground).mr(4.0));
    let list = |side: &'static str, name: &str, picked: &str, pick: Pick, counts| {
        let row = |m: &Machine| machine(look, my, m, side, m.id == picked, pick, counts);
        let group = card(look, machines.iter().map(row)).role("radiogroup").label(name);
        if page.busy {
            return group;
        }
        let at = ids.iter().position(|id| *id == picked);
        let ids = ids.clone();
        group.on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let Some(to) = step(at, ids.len(), key) else {
                return false;
            };
            pick(app, &ids[to]);
            tx.focus(row_key(side, &ids[to]), true);
            true
        })
    };
    let section = |title: &str, action: Option<El>, body: El| {
        let section = Section::new(title).child(body);
        match action {
            Some(e) => section.action(e).build(look),
            None => section.build(look),
        }
    };
    // Another list of machines is another key, so another mount.
    let watch = el()
        .key(format!("import/machines/{}", ids.join("\n")))
        .pin(Some(0.0), None, None, Some(0.0))
        .on_mount(|app: &mut App, _: &mut Tx| machines_moved(app));
    body([
        section(
            "From",
            refreshing(page.waiting > 0 && counted),
            list("from", "From", &from, pick_from, true),
        ),
        section("Projects", refreshing(page.scanning && page.projects.is_some()), listed),
        section("Onto", None, list("onto", "Onto", &onto, pick_onto, false)),
    ])
    .child(watch)
}

struct Machine<'a> {
    id: &'a str,
    name: String,
    /// Its `ServerKind` as the wire spells it, empty until it has said.
    kind: String,
}

impl Machine<'_> {
    fn of<'a>(app: &App, id: &'a str) -> Machine<'a> {
        Machine {
            id,
            name: app.cloud.server_name(id),
            kind: app.cloud.server(id).map(|s| s.kind).unwrap_or_default(),
        }
    }
}

type Pick = fn(&mut App, &str);

fn row_key(side: &str, id: &str) -> String {
    format!("import/{side}/{id}")
}

/// Where a key moves the pick of `count` rows. The arrows go round, and Home and
/// End are the ends.
fn step(at: Option<usize>, count: usize, key: &KeyEvent) -> Option<usize> {
    if count == 0 || key.mods.cmd || key.mods.ctrl || key.mods.alt {
        return None;
    }
    match key.key {
        Key::Home => Some(0),
        Key::End => Some(count - 1),
        Key::Right | Key::Down => Some(at.map_or(0, |at| (at + 1) % count)),
        Key::Left | Key::Up => Some(at.map_or(count - 1, |at| (at + count - 1) % count)),
        _ => None,
    }
}

fn machine(look: &Look, my: &Import, m: &Machine, side: &str, on: bool, pick: Pick, counts: bool) -> El {
    let glyph = match m.id {
        LOCAL => &dray::LAPTOP,
        _ => kind_glyph(Some(ServerKind::from_wire(&m.kind))),
    };
    let said = counts.then(|| match my.page.found.get(m.id) {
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
    let id = m.id.to_string();
    let inner = {
        let mut line = CardRow::new(m.name.as_str())
            .dim(!on)
            .icon(IconTile::new(glyph).dim(!on).build(look));
        if let Some(detail) = detail {
            line = line.detail(detail);
        }
        line.child(pick_mark(look, on)).build(look)
    };
    let act = (!my.page.busy).then_some(move |app: &mut App, _: &mut Tx| pick(app, &id));
    pickable(look, row_key(side, m.id), "radio", name.trim(), on, act, inner).tab_index(if on { 0 } else { -1 })
}

fn projects(app: &App, my: &Import) -> El {
    let look = app.look();
    let folder = || IconTile::new(&dray::FOLDER).dim(true).build(look);
    let alone = |title: Words| card(look, [CardRow::new(title).dim(true).icon(folder()).build(look)]);
    match my.page.projects.as_deref() {
        None => alone(row().child(spinner(14.0, look.c.muted_foreground)).into()),
        Some([]) => alone("No sessions to import".into()),
        Some(list) => card(look, list.iter().map(|p| project(app, my, p))),
    }
}

fn project(app: &App, my: &Import, p: &Project) -> El {
    let look = app.look();
    let on = my.page.picked.contains(&p.path);
    let agents = p.agents.iter().map(|a| {
        let (mark, label) = agent(app, &a.harness);
        mark.help(format!("{label} · {}", a.count))
    });
    let ink = if on { look.c.foreground } else { look.c.muted_foreground };
    let title = text(p.name.as_str())
        .font(type_::medium(type_::UI))
        .color(ink)
        .truncate();
    let inner = CardRow::new(row().min_w(0.0).child(title.help(p.path.clone())))
        .icon(IconTile::new(&dray::FOLDER).dim(!on).build(look))
        .detail(plural(p.sessions(), "session"))
        .child(row().gap(8.0).items_center().children(agents))
        .child(pick_mark(look, on))
        .build(look);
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

/// An agent's mark and what it is called. An added one's are what a server
/// says of it, and its mark keeps its own size, being no `svg` in React.
fn agent(app: &App, harness: &str) -> (El, String) {
    let ink = app.look().c.muted_foreground;
    let Some(on @ Harness::Acp(id)) = Harness::from_wire_name(harness) else {
        let on = Harness::from_wire_name(harness).unwrap_or(Harness::ClaudeCode);
        return (AgentIcon::new(on).el(14.0, ink), agent_label(harness).into());
    };
    let known = app.store.added_agent(on);
    let label = known.and_then(|a| a.label.as_deref()).unwrap_or(id);
    let picture = known.and_then(|a| a.icon.as_deref());
    let mark = AgentIcon::new(on).added(Some(label), picture).el(16.0, ink);
    (mark, label.into())
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    #[test]
    fn the_keys_go_round_the_machines() {
        let to = |at, key| {
            let mods = Mods::default();
            step(at, 3, &KeyEvent { key, mods })
        };
        assert_eq!(to(Some(2), Key::Down), Some(0));
        assert_eq!(to(Some(0), Key::Up), Some(2));
        assert_eq!(to(Some(1), Key::Home), Some(0));
        assert_eq!(to(Some(1), Key::End), Some(2));
        assert_eq!(to(Some(1), Key::Enter), None);
    }
}
