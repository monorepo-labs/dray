//! The dialogs over the page: a repo to set up, a build, a step's log, a pasted `.env`.

use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use ui_base::cloud::{parse_dotenv, provider_of};
use ui_base::dray_core::byo_boat::{BaseStatus, BoatBase, BuildStep, StepState};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{self, Button, Dialog, Look, Size, Variant, grow};
use ui_base::theme::ScrollBar;
use ui_base::{App, fade, radius, type_};
use ui_settings_rows::{IconTile, card};
use ui_signin::failure::failure_line;

use crate::model::{has_base, same_repo};
use crate::rows;
use crate::state::{self, Bases, Log, Picking};
use crate::{page, setup};

fn scrolls(look: &Look, e: El, max_h: f32) -> El {
    e.max_h(max_h)
        .scroll(ScrollSpec::default())
        .scroll_bar_styled(look.scroll_bar())
}

/// A dialog's title with its mark, as `DialogTitle` lays one out.
fn title(look: &Look, mark: Option<El>, name: &str) -> El {
    row().w_full().gap(8.0).items_center().children(mark).child(
        text(name.to_string())
            .font(type_::medium(type_::UI))
            .color(look.var("--popover-foreground"))
            .wrap()
            .grow(1.0)
            .min_w(0.0),
    )
}

/// Base from GitHub: any repo the account's GitHub reaches, not only one Dray has a checkout of.
pub fn pick_repo(app: &App, id: &str, picking: &Picking, bases: &[BoatBase]) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let (of, typed) = (id.to_string(), id.to_string());
    let search = kit::input(look, "bases/search", &picking.query, "Search repos", |e| {
        e.label("Search repos")
            .autofocus()
            .on_edit_opt(move |app: &mut App| picking_mut(app, &of).map(|p| &mut p.query))
    });
    let search = search
        .pl(33.0)
        .w_full()
        .child(
            icon(&lucide::SEARCH, 14.0)
                .color(c.muted_foreground)
                .pin(Some(10.0), Some(9.0), None, None),
        );

    let mut body = col().w_full().gap(12.0).child(search);
    if picking.repos.is_none() && picking.error.is_none() {
        body = body.child(rows::step_line(look, "Reading GitHub repos"));
    }
    body = body.children(failure_line(
        app,
        "bases/repo/failed",
        picking.error.as_ref(),
        |_, _| {},
    ));
    if let Some(repos) = &picking.repos {
        let wanted = picking.query.text.trim().to_lowercase();
        let shown = repos
            .iter()
            .filter(|r| wanted.is_empty() || r.slug.to_lowercase().contains(&wanted));
        let mut list: Vec<El> = shown
            .map(|r| repo_row(look, id, &r.slug, picking, bases, ink))
            .collect();
        if list.is_empty() {
            let none = text("No repos").font(type_::UI).color(c.muted_foreground);
            list.push(row().h(48.0).px(8.0).items_center().child(none));
        }
        // The rows' focus rings stand 4px out, which the scroll would cut.
        body = body.child(scrolls(
            look,
            col().key("bases/repos").ml(-4.0).mr(-4.0).px(4.0).children(list),
            320.0,
        ));
    }
    let (of, picked) = (typed.clone(), picking.picked.clone());
    let button = Button::new("bases/pick")
        .label("Set up")
        .size(Size::Sm)
        .disabled(picked.is_none())
        .build(look)
        .on_press(move |app: &mut App| {
            if let Some(repo) = &picked {
                set_up(app, &of, repo);
            }
        });
    body = body.child(row().w_full().justify_end().child(button));

    let mark = icon(&dray::GIT_HUB, 16.0).color(ink);
    app.float(|layer| {
        Dialog::new("bases/repo-dialog", "Base from GitHub")
            .heading(title(look, Some(mark), "Base from GitHub"))
            .width(440.0)
            .child(body)
            .build(look, layer, move |app: &mut App, _: &mut Tx| {
                if let Some(a) = app.part_mut::<Bases>().accounts.get_mut(&typed) {
                    a.picking = None;
                }
            });
    });
}

fn picking_mut<'a>(app: &'a mut App, id: &str) -> Option<&'a mut Picking> {
    app.part_mut::<Bases>().accounts.get_mut(id)?.picking.as_mut()
}

fn set_up(app: &mut App, id: &str, repo: &str) {
    if let Some(a) = app.part_mut::<Bases>().accounts.get_mut(id) {
        a.picking = None;
    }
    page::open(app, id, repo);
}

fn repo_row(look: &Look, id: &str, slug: &str, picking: &Picking, bases: &[BoatBase], ink: rune::Color) -> El {
    let c = &look.c;
    let (owner, name) = slug.split_once('/').unwrap_or((slug, ""));
    let picked = picking.picked.as_deref() == Some(slug);
    let built = bases.iter().any(|b| same_repo(&b.repo, slug) && has_base(b));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(name.to_string())
                .font(type_::medium(type_::UI))
                .color(ink)
                .truncate(),
        )
        .child(
            text(owner.to_string())
                .font(type_::XS)
                .color(c.muted_foreground)
                .truncate(),
        );
    let (press, twice) = ((id.to_string(), slug.to_string()), (id.to_string(), slug.to_string()));
    let e = row()
        .key(format!("bases/repo/{slug}"))
        .role("button")
        .label(slug.to_string())
        .h(48.0)
        .px(8.0)
        .gap(12.0)
        .items_center()
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .hover_fill(c.veil_raised)
        .child(IconTile::new(&dray::FOLDER).build(look))
        .child(words)
        .children(built.then(|| icon(&dray::CHECK, 16.0).color(c.accent_add)))
        .children(picked.then(|| icon(&lucide::CHECK, 14.0).color(ink)))
        .on_press(move |app: &mut App| {
            if let Some(p) = picking_mut(app, &press.0) {
                p.picked = Some(press.1.clone());
            }
        })
        .on_double_press(move |app: &mut App| set_up(app, &twice.0, &twice.1));
    kit::focus_ring(look, if picked { e.fill(c.veil_raised) } else { e })
}

/// How a step stands.
fn step_mark(look: &Look, state: StepState) -> El {
    let c = &look.c;
    match state {
        StepState::Done => icon(&dray::CHECK, 16.0).color(c.accent_add),
        StepState::Running => kit::spinner(16.0, look.var("--popover-foreground")),
        StepState::Failed => el().size(16.0, 16.0).radius(8.0).fill(c.destructive),
        // A 24-unit circle of radius 8.5 and stroke 2, at 16px.
        StepState::Waiting => row().size(16.0, 16.0).center().child(
            el().size(38.0 / 3.0, 38.0 / 3.0)
                .radius(19.0 / 3.0)
                .border(4.0 / 3.0, fade(c.muted_foreground, 0.4)),
        ),
    }
}

/// The error a failed step carries in its detail. A server before steps carried
/// theirs left the install command or the app's path there, which is no error,
/// so it counts only where the build's or an app's error matches.
pub fn step_error<'a>(base: &BoatBase, step: &'a BuildStep) -> Option<&'a str> {
    let detail = step.detail.as_deref().filter(|d| !d.is_empty())?;
    let said = step.log.as_deref().is_some_and(|l| !l.is_empty())
        || base.error.as_deref() == Some(detail)
        || base.failed_apps.iter().any(|f| f.error == detail);
    (step.state == StepState::Failed && said).then_some(detail)
}

/// A base building, step by step, over the Sandboxes page.
pub fn build(app: &App, id: &str, base: &BoatBase, name: &str, log: Option<&Log>) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let failed = base.status == BaseStatus::Failed;
    let provider = provider_of(id);
    let label = state::label(app, id);
    let provider_name = app.cloud.provider_label(provider);
    let mark = |size, ink| ui_plugins::sandbox_icon(app, provider, &provider_name, size, ink);

    let badge = row()
        .h(20.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .radius(radius::MD)
        .fill(c.veil_raised)
        .child(mark(12.0, c.muted_foreground))
        .child(
            text(label.clone())
                .font(type_::medium(type_::XS))
                .color(c.muted_foreground),
        );
    let titled = format!("{name} base");
    let head = title(look, Some(icon(&dray::FOLDER, 16.0).color(ink)), &titled).child(badge);

    let mut errors = Vec::new();
    let mut list = Vec::new();
    for (i, step) in base.steps.iter().enumerate() {
        let error = step_error(base, step);
        errors.extend(error);
        let waiting = step.state == StepState::Waiting;
        let mut line = row()
            .w_full()
            .h(40.0)
            .px(12.0)
            .gap(12.0)
            .items_center()
            .child(step_mark(look, step.state))
            .child(
                text(step.name.clone())
                    .font(type_::medium(type_::UI))
                    .color(if waiting { c.muted_foreground } else { ink }),
            )
            .child(grow());
        // Install's detail is the whole command, a line of cargo fetches long on a repo with many crates.
        if let Some(detail) = step.detail.as_deref().filter(|d| !d.is_empty() && error.is_none()) {
            let from = detail == format!("From {label}");
            line = line.child(
                row()
                    .min_w(0.0)
                    .shrink()
                    .gap(4.0)
                    .items_center()
                    .children(from.then(|| mark(12.0, c.muted_foreground)))
                    .child(
                        text(detail.to_string())
                            .font(type_::XS)
                            .color(c.muted_foreground)
                            .truncate(),
                    ),
            );
        }
        if let Some(key) = step.log.clone().filter(|l| !l.is_empty()) {
            let (of, repo, title) = (id.to_string(), base.repo.clone(), format!("{} log", step.name));
            let b = Button::new(format!("bases/step/{i}/log"))
                .label("Log")
                .variant(Variant::Outline)
                .size(Size::Sm);
            line = line.child(b.build(look).on_press(move |app: &mut App| {
                state::read_log(app, &of, &repo, &key, title.clone());
            }));
        }
        let error = error.map(|e| {
            let said = text(e.to_string())
                .font(type_::XS)
                .color(c.destructive)
                .wrap_anywhere()
                .selectable(true);
            let body = col()
                .key(format!("bases/step/{i}/error"))
                .w_full()
                .pr(12.0)
                .pb(10.0)
                .pl(40.0)
                .child(said);
            scrolls(look, body, 160.0).mt(-4.0)
        });
        list.push(col().w_full().child(line).children(error));
    }

    let leave = |app: &mut App| {
        let held = app.part_mut::<Bases>();
        held.watching = None;
        held.accounts.values_mut().for_each(|a| a.log = None);
    };
    let mut dialog = Dialog::new("bases/build-dialog", titled)
        .heading(if failed { head.pr(32.0) } else { head })
        .width(480.0)
        .child(card(look, list).fill(c.veil_raised));
    let own = base.error.as_deref().filter(|e| !e.is_empty() && !errors.contains(e));
    if let Some(error) = own.filter(|_| failed) {
        dialog = dialog.child(
            text(error.to_string())
                .font(type_::UI)
                .color(c.destructive)
                .wrap_anywhere(),
        );
    }
    let button = |key: &str, label: &str| Button::new(format!("bases/build/{key}")).label(label).size(Size::Sm);
    dialog = if failed {
        let close = button("close", "Close").variant(Variant::Outline).build(look);
        dialog.footer([close.on_press(leave)])
    } else {
        let (of, repo) = (id.to_string(), base.repo.clone());
        let cancel = button("cancel", "Cancel").variant(Variant::Outline).build(look);
        let away = button("away", "Run in background")
            .icon(&lucide::MINIMIZE2)
            .build(look)
            .pl(9.0);
        dialog.no_cross().footer([
            cancel.on_press(move |app: &mut App| state::cancel(app, &of, &repo)),
            away.on_press(leave),
        ])
    };
    app.float(|layer| dialog.build(look, layer, move |app: &mut App, _: &mut Tx| leave(app)));
    if let Some(log) = log {
        step_log(app, log);
    }
}

/// A failed step's whole output, opened at its end, where build tools say why they stopped.
pub fn step_log(app: &App, log: &Log) {
    let look = app.look();
    let c = &look.c;
    let ink = look.var("--popover-foreground");
    let mut dialog = Dialog::new("bases/log-dialog", log.title.clone())
        .heading(title(look, None, &log.title).pr(32.0))
        .width(720.0);
    if log.text.is_none() && log.error.is_none() {
        dialog = dialog.child(rows::step_line(look, "Reading log"));
    }
    if let Some(error) = failure_line(app, "bases/log/failed", log.error.as_ref(), |_, _| {}) {
        dialog = dialog.child(error);
    }
    if let Some(said) = &log.text {
        // CSS gives a line break at the end no line of its own.
        let said = if said.is_empty() {
            "Empty"
        } else {
            said.strip_suffix('\n').unwrap_or(said)
        };
        let body = text(said.to_string())
            .font(type_::XS)
            .color(ink)
            .wrap_anywhere()
            .selectable(true);
        dialog = dialog.child(
            col()
                .key("bases/log")
                .w_full()
                .min_h(96.0)
                .max_h(app.window.get().size.1 * 0.6)
                .px(12.0)
                .py(8.0)
                .radius(radius::LG)
                .fill(c.veil_raised)
                .scroll(ScrollSpec::stick_bottom())
                .child(body)
                .scroll_bar_styled(look.scroll_bar()),
        );
    }
    let button = |key: &str, label: &str| {
        Button::new(format!("bases/log/{key}"))
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
    };
    let copy = log.text.as_ref().filter(|t| !t.is_empty()).map(|_| {
        let (label, mark) = if log.copied {
            ("Copied", &lucide::CHECK)
        } else {
            ("Copy", &lucide::COPY)
        };
        button("copy", label).icon(mark).build(look).on_press(state::copy_log)
    });
    let close = button("close", "Close").build(look).on_press(state::close_log);
    app.float(|layer| {
        dialog
            .footer(copy.into_iter().chain([close]))
            .build(look, layer, |app: &mut App, _: &mut Tx| state::close_log(app));
    });
}

/// Paste .env: its lines as variables, counted as they are read.
pub fn paste_env(app: &App, edit: &TextEdit) {
    let look = app.look();
    let c = &look.c;
    let found = parse_dotenv(&edit.text).len();
    fn pasted(app: &mut App) -> Option<&mut Option<TextEdit>> {
        app.part_mut::<Bases>().page.as_mut().map(|p| &mut p.pasting)
    }
    let field = text_input(edit, type_::UI)
        .key("bases/env-text")
        .label(".env")
        .color(c.foreground)
        .w_full()
        .min_h(8.0 * type_::UI.line_height)
        .no_focus_ring()
        .autofocus()
        .return_inserts_newline(true)
        .on_edit_opt(move |app: &mut App| pasted(app)?.as_mut());
    let area = col()
        .key("bases/env-box")
        .w_full()
        .h(8.0 * type_::UI.line_height + 18.0)
        .px(11.0)
        .py(9.0)
        .radius(radius::LG)
        .border(1.0, if edit.focused { c.ring } else { c.input })
        .focus_within_ring(3.0, 0.0, fade(c.ring, 0.5))
        .scroll(ScrollSpec::default())
        .child(field)
        .scroll_bar_styled(look.scroll_bar());
    let shut = move |app: &mut App| {
        if let Some(open) = pasted(app) {
            *open = None;
        }
    };
    let cancel = Button::new("bases/env/cancel")
        .label("Cancel")
        .variant(Variant::Outline);
    let label = if found > 0 {
        format!("Add {found}")
    } else {
        "Add".into()
    };
    let add = Button::new("bases/env/add").label(label).disabled(found == 0);
    app.float(|layer| {
        Dialog::new("bases/env-dialog", "Paste .env")
            .width(480.0)
            .child(area)
            .footer([
                cancel.build(look).on_press(shut),
                add.build(look).on_press(setup::add_pasted),
            ])
            .build(look, layer, move |app: &mut App, _: &mut Tx| shut(app));
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base(more: serde_json::Value) -> BoatBase {
        let mut v = json!({ "repo": "acme/web", "status": "failed" });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn step(state: &str, detail: &str, log: Option<&str>) -> BuildStep {
        serde_json::from_value(json!({ "name": "Install", "state": state, "detail": detail, "log": log })).unwrap()
    }

    #[test]
    fn a_failed_steps_detail_is_its_error_only_where_something_says_so() {
        let plain = base(json!({}));
        let said = step("failed", "exit 1", None);
        assert_eq!(step_error(&plain, &said), None, "an older server's command");
        assert_eq!(
            step_error(&plain, &step("failed", "exit 1", Some("install"))),
            Some("exit 1")
        );
        assert_eq!(step_error(&base(json!({ "error": "exit 1" })), &said), Some("exit 1"));
        let app = base(json!({ "failedApps": [{ "path": "apps/web", "error": "exit 1" }] }));
        assert_eq!(step_error(&app, &said), Some("exit 1"));
        assert_eq!(step_error(&app, &step("done", "exit 1", None)), None);
    }
}
