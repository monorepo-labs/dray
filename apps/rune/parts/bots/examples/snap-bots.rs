//! `./snap bots`

use part_bots::{Bots, CLOUD, Form, State, said, sign_in};
use rune::{El, TextEdit, Tx};
use ui_base::cloud::{Server, ServerStatus};
use ui_base::dray_core::bots::BotAvatar;
use ui_base::dray_core::harness::Harness;
use ui_base::kit::{At, Button, Size, Variant};
use ui_base::{Action, App, Page, Part, Place, fixture, json, snapshot};

/// The composer's picker, until `pickers` draws it: its button alone.
struct Picker;

impl Part for Picker {
    fn id(&self) -> &'static str {
        "picker"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::ModelPicker(..)).then(|| {
            Button::new("model")
                .label("Opus 5.6 High")
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .muted()
                .build(app.look())
                .px(6.0)
        })
    }
}

fn setup(app: &mut App) {
    app.use_parts(&[&Bots, &Picker]);
    fixture::world(app);
    app.stage((1200.0, 800.0), |_| rune::el());
}

fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
}

fn form(app: &mut App, change: impl FnOnce(&mut Form)) {
    change(app.part_mut::<State>().form.as_mut().expect("open"));
}

/// Cloud on offer, a server that is up and one that is not.
fn servers(app: &mut App) {
    let server = |id: &str, name: &str, status: ServerStatus| Server {
        id: id.into(),
        name: name.into(),
        on: true,
        status,
        ..Server::default()
    };
    app.cloud.set_servers(vec![
        server("s1", "Studio", ServerStatus::Connected),
        server(
            "s2",
            "The build machine in the back office upstairs",
            ServerStatus::Disconnected,
        ),
    ]);
    app.answers(&[("cloud_api", json!({ "payments": true, "priceCents": 1200 }))]);
}

fn new_bot(app: &mut App) {
    setup(app);
    servers(app);
    act(app, Action::Go(Page::NewBot));
}

fn edit_bot(app: &mut App) {
    setup(app);
    servers(app);
    act(app, Action::EditBot("bot".into()));
}

fn below(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(id.into(), rune::Side::Bottom));
}

fn main() {
    snapshot::run(&[
        ("newbot", |app| {
            setup(app);
            act(app, Action::Go(Page::NewBot));
        }),
        // As the sidebar's row opens it, with no handler of this part's.
        ("newbot-page", |app| {
            setup(app);
            app.nav.page = Page::NewBot;
        }),
        ("newbot-dialog", new_bot),
        ("newbot-named", |app| {
            new_bot(app);
            form(app, |f| {
                f.name = TextEdit::new("Release manager");
                f.avatar = BotAvatar {
                    shape: "clover".into(),
                    hue: 295.0,
                    colour: Some("purple".into()),
                };
            });
        }),
        ("newbot-cloud", |app| {
            new_bot(app);
            form(app, |f| {
                f.name = TextEdit::new("Ada");
                f.server = CLOUD.into();
            });
        }),
        ("newbot-busy", |app| {
            new_bot(app);
            form(app, |f| {
                f.name = TextEdit::new("Ada");
                f.busy = true;
            });
        }),
        ("newbot-failed", |app| {
            new_bot(app);
            let why = "Couldn't start the chat: claude exited with status 1 before it said anything, and /home/ada/.dray/bots/ada/AGENTS.md was left as it was.";
            form(app, |f| {
                f.name = TextEdit::new("Ada");
                f.error = Some(said(why));
            });
        }),
        ("newbot-servers", |app| {
            new_bot(app);
            below(app, "bot-form/server");
        }),
        ("newbot-stances", |app| {
            new_bot(app);
            below(app, "bot-form/stance");
        }),
        ("newbot-pi", |app| {
            setup(app);
            app.chats(|store| store.set_harness(Harness::Pi));
            act(app, Action::Go(Page::NewBot));
        }),
        ("editbot-dialog", edit_bot),
        ("editbot-move", |app| {
            edit_bot(app);
            form(app, |f| f.move_to = Some("s2".into()));
        }),
        // A turn runs, so the picker and Move are off.
        ("editbot-working", |app| {
            edit_bot(app);
            form(app, |f| f.move_to = Some("s1".into()));
            let bot = app.store.bots.iter().find(|b| b.id == "bot").expect("a bot");
            let home = json!({ "cwd": bot.path, "projectPath": bot.path, "status": "in_progress" });
            let chat = ui_base::store::fixture::session_json("busy", "Developer", "2026-01-01T12:00:00Z", home);
            app.store.land_sessions(json!([chat]));
        }),
        ("editbot-long", |app| {
            edit_bot(app);
            form(app, |f| {
                f.name = TextEdit::new("The bot that watches every release and writes the notes for it")
            });
        }),
        ("editbot-bare", |app| {
            setup(app);
            app.store.land_sessions(json!([]));
            act(app, Action::EditBot("bot".into()));
        }),
        ("editbot-signin", |app| {
            edit_bot(app);
            app.part_mut::<ui_signin::Machines>().call = |app, _, cmd, _, land| {
                let reply = match cmd {
                    "agent_sign_in_choices" => json!({ "options": [], "providers": [] }),
                    "agent_availability" => json!([]),
                    "agent_login_start" => json!({ "url": "https://example.com/login" }),
                    _ => return,
                };
                land(app, Ok(reply), &mut Tx::default());
            };
            sign_in(app, "cm", Harness::ClaudeCode);
        }),
        ("delete", |app| {
            setup(app);
            act(app, Action::DeleteBot("bot".into()));
        }),
    ]);
}
