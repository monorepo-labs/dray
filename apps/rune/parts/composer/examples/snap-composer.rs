//! `./snap composer`

use part_composer::Composer;
use ui_base::dray_core::attachments::Attachment;
use ui_base::rune::{El, Tx, col, row, text};
use ui_base::store::Load;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, Page, Part, Place, Start, Value, View, fixture, json, snapshot, type_};

/// Stands where the notices, the pickers and the menus do, which are other parts.
struct Around;

impl Part for Around {
    fn id(&self) -> &'static str {
        "around"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let look = app.look();
        let says = |words: &str| {
            let words = text(words.to_string()).font(type_::UI).color(look.c.muted_foreground);
            row().h(28.0).px(8.0).items_center().child(words)
        };
        match place {
            Place::ComposerModel(_) => Some(says("Opus 5.5 · High")),
            Place::ComposerTools(None) => Some(says("dray")),
            Place::ComposerStance(_) => Some(says("Auto")),
            Place::Attachments(tray) => {
                let tiles = ui_attachments::pinned(app, tray.key).iter();
                let tiles = tiles.map(|p| says(&p.file.name).h(56.0).radius(8.0).fill(look.c.muted));
                let tiles: Vec<_> = tiles.collect();
                (!tiles.is_empty()).then(|| row().px(12.0).pt(12.0).gap(8.0).children(tiles))
            }
            _ => None,
        }
    }
}

fn stage(app: &mut App) {
    app.use_parts(&[&Composer, &Around]);
    fixture::world(app);
    app.answer_with(&["get_session_by_id"], |_, _| snapshot::WAITING);
}

fn page(app: &App) -> El {
    let session = app.nav.session.as_deref();
    let words = "The transcript, behind the card. ".repeat(3);
    let behind = text(words).font(type_::CHAT).color(app.look().c.foreground);
    let column = col().w_full().h_full().justify_end().fill(app.look().c.background);
    let behind = session.map(|_| row().w_full().justify_center().py(8.0).child(behind));
    column.children(behind).children(app.draw(Place::Composer(session)))
}

fn task(app: &mut App, id: &str) {
    stage(app);
    app.nav.page = Page::Task;
    app.nav.view = View::Chat;
    app.nav.session = Some(id.into());
    app.store.open(id).load = Load::Ready;
    // The store looks at the task, as it does ahead of a frame.
    app.chats(|_| ());
    app.stage((800.0, 220.0), page);
}

fn new_task(app: &mut App) {
    stage(app);
    app.nav.page = Page::NewTask;
    app.nav.session = None;
    app.part_mut::<Start>().project = Some(fixture::DRAY.into());
    app.stage((800.0, 260.0), page);
}

fn write(app: &mut App, said: &str) {
    let session = app.nav.session.clone();
    let compose = Action::Compose {
        session,
        text: said.into(),
        caret: said.len(),
    };
    app.act(compose, &mut Tx::default());
}

fn filled(app: &mut App, id: &str, used: u64) {
    app.store.open(id);
    let usage = json!({
        "inputTokens": 1, "outputTokens": 1, "cacheReadTokens": 0, "cacheCreationTokens": 0,
        "contextWindow": { "usedTokens": used, "maxTokens": 200_000 },
    });
    let done = json!({ "type": "turn_completed", "status": "success", "usage": usage });
    app.store.event("agent_event", &event_json(id, "t", 3, done));
}

const CHIPS: &str =
    "Look at @src/lib/lostSends.ts and tell me\nwhy the second send is held when the first one never answered";

fn file(name: &str, image: bool, size: u64) -> Attachment {
    let square = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0MCIgaGVpZ2h0PSI0MCI+PHJlY3Qgd2lkdGg9IjQwIiBoZWlnaHQ9IjQwIiBmaWxsPSIjNmE4ZmQ4Ii8+PC9zdmc+";
    let of: Value = json!({
        "path": format!("/home/ada/{name}"), "name": name, "isImage": image, "size": size,
        "mimeType": if image { "image/svg+xml" } else { "text/plain" }, "preview": image.then_some(square),
    });
    serde_json::from_value(of).expect("an attachment")
}

fn main() {
    snapshot::run(&[
        ("new", new_task),
        ("new-text", |app| {
            new_task(app);
            write(app, "Find out why the sidebar jumps when a pull request merges");
        }),
        ("follow-up", |app| {
            task(app, "idle");
            filled(app, "idle", 171_000);
        }),
        ("one-line", |app| {
            task(app, "idle");
            filled(app, "idle", 41_000);
            write(app, "Now do the same for the settled list");
        }),
        ("multiline", |app| {
            task(app, "idle");
            write(app, CHIPS);
        }),
        ("busy", |app| task(app, "working")),
        ("busy-text", |app| {
            task(app, "working");
            write(app, "And after that, the docs");
        }),
        ("suggested", |app| {
            task(app, "idle");
            let guess = json!({ "sessionId": "idle", "text": "Run the tests and open a pull request" });
            app.server_event("prompt_suggestion", guess, &mut Tx::default());
        }),
        ("attached", |app| {
            task(app, "idle");
            let files = vec![
                file("before.png", true, 4_000),
                file("after.png", true, 4_000),
                file("trace.log", false, 90_000),
            ];
            ui_attachments::restore(app, Some("idle"), files, &mut Tx::default());
            write(app, "What changed between these?");
        }),
        ("error", |app| {
            task(app, "idle");
            let why =
                "fatal: could not read from remote repository\n\nPlease make sure you have the correct access rights.";
            write(app, "Push it");
            app.act(Action::ComposerError(Some(why.into())), &mut Tx::default());
        }),
        ("settled", |app| {
            task(app, "idle");
            let i = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
            let i = i.expect("the world's own");
            (i.archived, i.worktree_name) = (true, Some("calm-owl".into()));
        }),
        ("draft", |app| {
            new_task(app);
            app.part_mut::<Start>().draft = Some("d1".into());
            app.part_mut::<Start>().nudged = true;
        }),
    ]);
}
