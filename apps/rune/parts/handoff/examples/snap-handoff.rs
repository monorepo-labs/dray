//! `./snap handoff`
//!
//! The row is shut until the pointer is on it, and a remove asks once pressed:
//! `./snap handoff row --script parts/handoff/fixtures/open.json --at 1`, and
//! `row-many` and `row-held` the same way;
//! `./snap handoff tab-custom --script parts/handoff/fixtures/remove.json`.

use part_handoff::Handoff;
use ui_base::rune::{El, ScrollSpec, col, row, text};
use ui_base::store::Load;
use ui_base::{App, Page, Part, Place, Value, fixture, json, radius, snapshot, type_};

/// Holds every send, as an agent's update does.
struct Holding;

impl Part for Holding {
    fn id(&self) -> &'static str {
        "holding"
    }

    fn holds_send(&self, _: Option<&str>, _: &App) -> Option<String> {
        Some("Updating Codex. Send once it finishes.".into())
    }
}

/// A dirty branch with work and no pull request, as the demo page has it.
fn stage(app: &mut App, parts: &'static [&'static dyn Part], config: Value) {
    app.use_parts(parts);
    fixture::world(app);
    app.prefs.set("ade.handoff", config);
    app.answers(&[(
        "work_status",
        json!({ "dirty": 2, "branch": "feature", "defaultBranch": "main", "aheadOfBase": 1 }),
    )]);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    app.store.chats.entry("idle".into()).or_default().load = Load::Ready;
}

/// The row over a card, in `demo/handoff-buttons.html`'s own box.
fn over_a_card(app: &App) -> El {
    let look = app.look();
    let words = text("Composer").font(type_::UI).color(look.c.muted_foreground);
    let card = row()
        .w_full()
        .h(96.0)
        .items_start()
        .padding(13.0)
        .radius(radius::XXL)
        .border(1.0, look.c.border)
        .fill(look.var("--surface-card"))
        .child(words);
    col()
        .w_full()
        .h_full()
        .fill(look.sheet())
        .pt(40.0)
        .children(app.draw(Place::Handoff("idle")))
        .child(card)
}

fn wide(app: &mut App, parts: &'static [&'static dyn Part], config: Value) {
    stage(app, parts, config);
    app.stage((768.0, 160.0), over_a_card);
}

fn narrow(app: &mut App, config: Value) {
    stage(app, &[&Handoff], config);
    app.stage((415.0, 160.0), over_a_card);
}

fn tab(app: &mut App, config: Value) {
    stage(app, &[&Handoff], config);
    app.stage((640.0, 640.0), |app| {
        let tab = app.draw(Place::SettingsTab("composer"));
        let page = col().w_full().shrink_by(0.0).padding(32.0).children(tab);
        let sheet = col().w_full().h_full().fill(app.look().sheet());
        sheet.child(col().w_full().h_full().scroll(ScrollSpec::default()).child(page))
    });
}

/// Two of the reader's own among the built-ins, one switched off.
fn mixed() -> Value {
    json!([
        { "kind": "builtin", "id": "commit", "on": true },
        { "kind": "custom", "id": "lint", "label": "Lint", "prompt": "run the linter and fix what it finds" },
        { "kind": "builtin", "id": "pr", "on": false },
        { "kind": "custom", "id": "plan", "label": "", "prompt": "write down what is left:\n- the parts not ported\n- the tests that fail\n- what you would do next" },
        { "kind": "builtin", "id": "runServer", "on": true },
    ])
}

fn many() -> Value {
    let own = [
        ("a", "Rebase onto main and force-push the branch", "rebase"),
        ("b", "Lint", "lint"),
        ("c", "", "write the changelog entry for this"),
        ("d", "Run every test", "test"),
    ];
    let own = own.map(|(id, label, prompt)| json!({ "kind": "custom", "id": id, "label": label, "prompt": prompt }));
    own.to_vec().into()
}

fn long() -> Value {
    let checklist = (1..=12).map(|i| format!("{i}. check the next thing on the list\n"));
    json!([
        { "kind": "custom", "id": "empty", "label": "", "prompt": "" },
        { "kind": "custom", "id": "long", "label": "Rebase onto main and force-push the branch", "prompt": checklist.collect::<String>() },
    ])
}

fn off() -> Value {
    json!(["commit", "pr", "runServer"].map(|id| json!({ "kind": "builtin", "id": id, "on": false })))
}

fn main() {
    snapshot::run(&[
        ("row", |app| wide(app, &[&Handoff], Value::Null)),
        ("row-mixed", |app| wide(app, &[&Handoff], mixed())),
        ("row-held", |app| wide(app, &[&Handoff, &Holding], Value::Null)),
        ("row-narrow", |app| narrow(app, Value::Null)),
        ("row-many", |app| narrow(app, many())),
        ("tab", |app| tab(app, Value::Null)),
        ("tab-custom", |app| tab(app, mixed())),
        ("tab-long", |app| tab(app, long())),
        ("tab-off", |app| tab(app, off())),
    ]);
}
