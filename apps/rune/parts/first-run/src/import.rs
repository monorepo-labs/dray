//! The offer to bring in the reader's sessions from other agents (#2294), shown
//! only where some were found: each folder on a switch, all on, with the total
//! picked in the headline (`ImportStep.tsx`, `lib/importSessions.ts`).

use std::collections::BTreeSet;

use rune::{Cursor, El, Key, ScrollSpec, TextStyle, Tx, col, icon, row, text};
use serde::Deserialize;
use ui_base::agents::agent_label;
use ui_base::dray_core::analytics::OnboardingStep;
use ui_base::dray_core::harness::Harness;
use ui_base::icons::{AgentIcon, dray};
use ui_base::kit::{spinner, switch, switch_disabled};
use ui_base::store::LOCAL;
use ui_base::{App, Detail, Outcome, Report, Value, error_text, json};

use crate::flow::{self, Step};
use crate::page::{FADE, body, face, failure, headline, hint, hints, line, step, white, width};
use crate::task;

/// One project holding sessions to bring in.
#[derive(Clone, Debug, Deserialize)]
pub struct Project {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub agents: Vec<Count>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Count {
    pub harness: Harness,
    pub count: usize,
}

type Paths = BTreeSet<String>;

/// What a scan found, and what is picked of it.
#[derive(Default)]
pub struct Import {
    /// `None` only while the first scan runs.
    pub projects: Option<Vec<Project>>,
    picked: Paths,
    /// What was listed when the picks were made.
    seen: Paths,
    busy: bool,
    error: Option<String>,
    at: usize,
}

/// How many sessions importing the `picked` projects brings in.
fn sessions_in(projects: &[Project], picked: &Paths) -> usize {
    let picked = projects.iter().filter(|p| picked.contains(&p.path));
    picked.flat_map(|p| &p.agents).map(|a| a.count).sum()
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "3 projects · 43 sessions" for the `picked` ones.
fn total_of(projects: &[Project], picked: &Paths) -> String {
    let n = projects.iter().filter(|p| picked.contains(&p.path)).count();
    let sessions = plural(sessions_in(projects, picked), "session");
    format!("{} · {sessions}", plural(n, "project"))
}

/// The picks after a scan: a project listed before keeps the reader's pick, one
/// new to the list comes picked (#2324).
fn repick(found: &[Project], seen: &Paths, picked: &Paths) -> Paths {
    let kept = |p: &&Project| !seen.contains(&p.path) || picked.contains(&p.path);
    found.iter().filter(kept).map(|p| p.path.clone()).collect()
}

/// Looks for sessions to bring in, then runs `then`. Started with the flow, so
/// the offer is ready by the time it comes up.
pub fn scan(app: &mut App, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    let run = flow::flow(app).run;
    app.call_to(Some(LOCAL), "import_scan", json!({}), move |app, reply, tx| {
        let Some(flow) = flow::still(app, run) else { return };
        let it = &mut flow.import;
        match reply {
            Ok(list) => {
                // A server with no import answers something else, or nothing.
                let found = read(list);
                it.picked = repick(&found, &it.seen, &it.picked);
                it.seen = found.iter().map(|p| p.path.clone()).collect();
                it.projects = Some(found);
            }
            // A failed one leaves a list already there standing.
            Err(_) => drop(it.projects.get_or_insert_default()),
        }
        then(app, tx);
    });
}

fn read(list: Value) -> Vec<Project> {
    serde_json::from_value(list).unwrap_or_default()
}

fn import(app: &mut App) -> &mut Import {
    &mut flow::flow(app).import
}

fn toggle(app: &mut App, path: &str) {
    let it = import(app);
    if it.busy {
        return;
    }
    if !it.picked.remove(path) {
        it.picked.insert(path.into());
    }
}

/// Imports what is picked, then scans again so what came in is no longer offered.
fn go(app: &mut App, tx: &mut Tx) {
    let run = flow::flow(app).run;
    let it = import(app);
    if it.busy {
        return;
    }
    let list = it.projects.as_deref().unwrap_or_default();
    if sessions_in(list, &it.picked) == 0 {
        return done(app, 0, tx);
    }
    let picked = list.iter().filter(|p| it.picked.contains(&p.path));
    let args = json!({ "projects": picked.map(|p| &p.path).collect::<Vec<_>>() });
    (it.busy, it.error) = (true, None);
    app.call_to(Some(LOCAL), "import_sessions", args, move |app, reply, _| {
        let Some(flow) = flow::still(app, run) else { return };
        match reply {
            Ok(result) => {
                let imported = result["imported"].as_u64().unwrap_or_default();
                scan(app, move |app, tx| {
                    import(app).busy = false;
                    done(app, imported, tx);
                });
            }
            Err(e) => (flow.import.busy, flow.import.error) = (false, Some(error_text(&e))),
        }
    });
}

fn skip(app: &mut App, tx: &mut Tx) {
    if !import(app).busy {
        done(app, 0, tx);
    }
}

fn done(app: &mut App, imported: u64, tx: &mut Tx) {
    app.report(Report::Onboarding(
        OnboardingStep::Import,
        Outcome::Done,
        Detail::default(),
    ));
    if imported > 0 {
        // Imported work is the first thing to carry on, so the bot's chat opens
        // on it rather than asking what to start.
        task::started(app, None, tx);
    } else {
        flow::go(app, Step::Task);
    }
}

fn walk(app: &mut App, by: i64) {
    let it = import(app);
    let n = it.projects.as_ref().map_or(0, Vec::len);
    if n > 0 {
        it.at = (it.at as i64 + by).rem_euclid(n as i64) as usize;
    }
}

/// Whether it took `key`.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Up => walk(app, -1),
        Key::Down => walk(app, 1),
        Key::Text(space) if space == " " => {
            let it = import(app);
            let current = it.projects.as_ref().and_then(|list| list.get(it.at));
            if let Some(path) = current.map(|p| p.path.clone()) {
                toggle(app, &path);
            }
        }
        Key::Enter => go(app, tx),
        Key::Escape => skip(app, tx),
        _ => return false,
    }
    true
}

fn project(app: &App, i: usize, p: &Project, it: &Import) -> El {
    const NUMBER: TextStyle = line(13.0, 18.0);
    let (on, current) = (it.picked.contains(&p.path), i == it.at);
    let counts = p.agents.iter().map(|a| {
        row()
            .items_center()
            .gap(4.0)
            .role("img")
            .label(agent_label(app, a.harness).to_string())
            .child(AgentIcon::new(a.harness).el(16.0, white(0.4)))
            .children((a.count > 1).then(|| {
                text(a.count.to_string())
                    .font(NUMBER)
                    .font_features([(*b"tnum", 1)])
                    .color(white(0.4))
            }))
    });
    let (path, named) = (p.path.clone(), format!("import/{}/switch", p.path));
    let press = move |app: &mut App, _: &mut Tx| toggle(app, &path);
    let switch = if it.busy {
        switch_disabled(app.look(), &named, &p.name, on)
    } else {
        switch(app.look(), &named, &p.name, on).on_press(press.clone())
    };
    row()
        .key(format!("import/{}", p.path))
        .w_full()
        .h(40.0)
        .shrink_by(0.0)
        .items_center()
        .gap(16.0)
        .cursor(Cursor::Pointer)
        .opacity(if current { 1.0 } else { 0.55 })
        .opacity_motion(FADE)
        .animated_changes()
        .frame_motion(rune::Anim::INSTANT)
        .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
            if over {
                import(app).at = i;
            }
        })
        .on_press(press)
        .tab_index(-1)
        .no_focus_ring()
        .child(
            row()
                .w(48.0)
                .shrink_by(0.0)
                .justify_center()
                .child(icon(&dray::FOLDER, 20.0).color(white(0.4))),
        )
        .child(
            text(p.name.clone())
                .font(line(20.0, 28.0))
                .color(white(if on { 1.0 } else { 0.4 }))
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .truncate()
                .help(p.path.clone()),
        )
        .child(row().shrink_by(0.0).items_center().gap(16.0).children(counts))
        .child(switch.tab_index(-1).shrink_by(0.0))
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    let shown = flow::shown(app)?;
    let it = &shown.import;
    let list = it.projects.as_deref().unwrap_or_default();
    let rest = total_of(list, &it.picked);
    let head = row()
        .w(width(app))
        .h(40.0)
        .items_center()
        .gap(16.0)
        .child(face(app, &shown.avatar, 40.0, "small", false))
        .child(headline(app, "Import sessions", &rest));
    let rows = list.iter().enumerate().map(|(i, p)| project(app, i, p, it));
    let rows = col()
        .key("import/list")
        .w(width(app))
        .mt(48.0)
        .max_h(320.0)
        .scroll(ScrollSpec::default())
        .children(rows);
    let body = body()
        .child(head)
        .child(rows)
        .children(it.error.as_deref().map(failure));
    let enter = match (it.busy, sessions_in(list, &it.picked)) {
        (true, _) => hint(&["↵"], "Importing"),
        (false, 0) => hint(&["↵"], "Done").does(go),
        (false, _) => hint(&["↵"], "Import").does(go),
    };
    let keys = hints([
        hint(&["↑", "↓"], "Pick"),
        hint(&["space"], "Switch"),
        enter,
        hint(&["esc"], "Not now").bright().does(skip),
    ]);
    let busy = it.busy.then(|| {
        row()
            .absolute(0.0, 548.0)
            .w_full()
            .justify_center()
            .child(spinner(16.0, white(0.6)))
    });
    Some(step(crate::page::rise(body, t), keys, busy))
}

/// `importSessions.test.ts`, the cases this step has a part in.
#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<Project> {
        read(json!([
            { "path": "/a", "name": "a", "attached": true,
              "agents": [{ "harness": "claude_code", "count": 20 }, { "harness": "codex", "count": 2 }] },
            { "path": "/b", "name": "b", "attached": false,
              "agents": [{ "harness": "pi", "count": 1 }, { "harness": "claude_code", "count": 3 }] },
        ]))
    }

    fn set(paths: &[&str]) -> Paths {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn counts_only_the_picked_projects_sessions() {
        assert_eq!(sessions_in(&projects(), &set(&["/a", "/b"])), 26);
        assert_eq!(sessions_in(&projects(), &set(&["/b"])), 4);
        assert_eq!(sessions_in(&projects(), &set(&[])), 0);
    }

    #[test]
    fn says_the_picked_total_as_projects_and_sessions() {
        assert_eq!(total_of(&projects(), &set(&["/a", "/b"])), "2 projects · 26 sessions");
        assert_eq!(total_of(&projects(), &set(&["/b"])), "1 project · 4 sessions");
        assert_eq!(total_of(&projects(), &set(&[])), "0 projects · 0 sessions");
    }

    #[test]
    fn keeps_an_unpicked_project_unpicked_across_a_scan_and_picks_a_new_one() {
        let c = json!([{ "path": "/c", "name": "c", "agents": [{ "harness": "pi", "count": 1 }] }]);
        let after: Vec<_> = projects().into_iter().chain(read(c)).collect();
        assert_eq!(repick(&after, &set(&["/a", "/b"]), &set(&["/a"])), set(&["/a", "/c"]));
        assert_eq!(repick(&projects()[1..], &set(&["/a", "/b"]), &set(&["/a"])), set(&[]));
        assert_eq!(repick(&projects(), &set(&[]), &set(&[])), set(&["/a", "/b"]));
    }

    #[test]
    fn a_server_with_no_import_offers_nothing() {
        assert!(read(Value::Null).is_empty());
        assert!(read(json!({ "error": "no" })).is_empty());
    }
}
