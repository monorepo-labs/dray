//! `./snap browser`

use part_browser::Browser;
use part_browser::extensions::{Adding, Extension, Review};
use part_browser::prompts::{Ask, Asked, DialogKind, Form, Open, PermissionKind};
use part_browser::settings::{COPY_FROM, Naming};
use part_browser::web::{Field, Pane, Viewport, Web};
use rune::{El, Side, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, switch};
use ui_base::{
    App, Chromium, Engine, Page, Part, Place, TerminalPlace, Turn, Value, View, fade, fixture, json, radius, snapshot,
    type_,
};
use ui_settings_rows::{CardRow, IconTile, card};

const ID: &str = "working";
const BITWARDEN: &str = "nngceckbapebfimnlniiiahkandclblb";
const STORE_PAGE: &str = "https://chromewebstore.google.com/detail/1password/aeblfdkhhhdcdjpifhhbdiojplfjncoa";

/// The bar's own, which the part keeps to itself.
static PUZZLE: rune::Icon = rune::Icon::svg(
    "lucide-puzzle",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/></svg>"##,
);

/// Stands where the engine's page goes.
struct FakePage;

impl Part for FakePage {
    fn id(&self) -> &'static str {
        "engine"
    }

    fn draw(&self, place: Place, _: &App) -> Option<El> {
        matches!(place, Place::WebPage(..)).then(acme)
    }

    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        app.part::<Row>().map(|r| r.0.clone())
    }
}

/// What the titlebar's row says a new tab may become.
struct Row(Vec<Turn>);

impl Default for Row {
    fn default() -> Self {
        let own = TerminalPlace::Own { server: "local".into() };
        Row(vec![Turn::Diff, Turn::Files, Turn::Terminal(own)])
    }
}

fn acme() -> El {
    let ink = |n| rune::Color::srgb(n);
    let words =
        |s: &str, size: f32, weight: f32, n| text(s.to_string()).font(TextStyle::new(size, weight)).color(ink(n));
    let card = || el().h(140.0).grow(1.0).radius(10.0).fill(ink(0xf3f4f6));
    let bar = row()
        .h(52.0)
        .px(20.0)
        .items_center()
        .fill(ink(0xfafafa))
        .child(words("Acme", 16.0, 700.0, 0x111111));
    col()
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .fill(ink(0xffffff))
        .child(bar)
        .child(
            col()
                .padding(20.0)
                .gap(20.0)
                .child(words("Ship faster with Acme", 28.0, 700.0, 0x111111))
                .child(row().gap(16.0).child(card()).child(card()))
                .child(row().gap(16.0).child(card()).child(card())),
        )
}

fn data() -> Value {
    serde_json::from_str(include_str!("../fixtures/world.json")).expect("the fixture parses")
}

fn event(app: &mut App, name: &str, payload: Value) {
    Browser.event(name, &payload, app, &mut Tx::default());
}

fn web(app: &mut App) -> &mut Web {
    app.part_mut::<Web>()
}

fn world(app: &mut App) {
    app.use_parts(&[&Browser, &FakePage]);
    fixture::world(app);
    let data = data();
    app.answers(&[
        ("browser_history", data["history"].clone()),
        ("list_local_servers", data["servers"].clone()),
        ("browser_profiles", data["profiles"].clone()),
        (
            "chromium_status",
            json!({ "state": "ready", "version": "151.3.24", "sizeBytes": 327_000_000 }),
        ),
    ]);
    app.nav.page = Page::Task;
    app.nav.session = Some(ID.into());
    app.nav.view = View::Browser;
    Browser.connected(app);
    app.stage((860.0, 640.0), |app| sheet(app, Place::View(View::Browser, ID)));
}

/// What the main column is drawn on.
fn sheet(app: &App, place: Place) -> El {
    let page = app.draw(place).unwrap_or_else(el);
    col().w_full().h_full().fill(app.look().sheet()).child(page)
}

/// The start page, with nothing open, under a row that can turn its tab.
fn start(app: &mut App) {
    world(app);
    app.part_mut::<Row>();
    tabs(app, json!([]));
    app.nav.view = View::Browser;
}

fn tabs(app: &mut App, tabs: Value) {
    event(app, "browser_tabs", json!({ "sessionId": ID, "tabs": tabs }));
}

/// The fixture's tabs, with `more` laid over the first.
fn page(app: &mut App, more: Value) {
    world(app);
    let mut all = data()["tabs"].clone();
    for (key, value) in more.as_object().expect("an object") {
        all[0][key] = value.clone();
    }
    tabs(app, all);
}

/// The three extensions What's New shows, each with its icon at a size to be drawn large.
const SHOWN: [(&str, &[u8]); 3] = [
    (
        "uBlock Origin Lite",
        include_bytes!("../fixtures/icons/ublock-origin-lite.png"),
    ),
    ("Bitwarden", include_bytes!("../fixtures/icons/bitwarden.png")),
    ("Dark Reader", include_bytes!("../fixtures/icons/dark-reader.png")),
];

/// One of their icons. Not the app's own, which are kept at 64 pixels.
fn large(bytes: &[u8], size: f32) -> El {
    let drawn = rune::image::raster_rgba_contain(bytes, 256, 256, rune::ImageLimits::default());
    let (w, h, rgba) = drawn.expect("the icon decodes");
    el().size(size, size).pixels(&rune::Pixels::from_rgba(w, h, rgba))
}

/// What's New's picture, `changelog/browser-extensions.png`: Settings' rows, without
/// their versions and menus. 2560×1440 at `--scale 8`.
fn picture(app: &mut App) {
    app.stage((320.0, 180.0), |app| {
        let look = app.look();
        let rows = SHOWN.map(|(name, icon)| {
            let tile = IconTile::new(large(icon, 20.0)).build(look);
            let on = switch(look, name, name, true);
            CardRow::new(name).icon(tile).child(on).build(look).pr(14.0)
        });
        let ground = col().w_full().h_full().center().fill(look.sheet());
        ground.child(col().w(284.0).child(card(look, rows)))
    });
}

/// The other take: the bar with all three pinned, and its menu of them.
fn picture_bar(app: &mut App) {
    const MENU: &str = "puzzle";
    app.stage((320.0, 180.0), |app| {
        let look = app.look();
        let ink = look.c.foreground;
        let tool = |key: &str, glyph| {
            let tool = Button::new(key).icon(glyph).icon_size(14.0).variant(Variant::Ghost);
            tool.size(Size::IconSm).build(look)
        };
        let button = |mark: El| row().size(28.0, 28.0).center().child(mark);
        let items = SHOWN.map(|(name, icon)| {
            let pin = rune::icon(&lucide::PIN_FILLED, 14.0).color(ink);
            Item::new(name).lead(large(icon, 16.0)).trail(pin.mr(4.0)).into()
        });
        let menu = Menu::new(MENU, At::Key(MENU.into(), Side::Bottom), items.into());
        let menu = menu.ui_text().width(192.0).align_end();
        app.float(|layer| menu.build(look, layer, |_: &mut App, _: &mut Tx| {}));
        let puzzle = button(icon(&PUZZLE, 18.0).color(ink)).key(MENU).radius(radius::MD);
        let bar = row()
            .h(44.0)
            .px(8.0)
            .gap(2.0)
            .items_center()
            .fill(look.c.card)
            .border_sides([0.0, 0.0, 1.0, 0.0], fade(ink, 0.1))
            .child(tool("back", &lucide::ARROW_LEFT))
            .child(tool("reload", &lucide::ROTATE_CW))
            .child(text("youtube.com").font(type_::UI).color(ink).px(6.0).grow(1.0))
            .children(SHOWN.map(|(_, icon)| button(large(icon, 20.0))))
            .child(puzzle.fill(fade(ink, 0.1)));
        let window = col().w(284.0).h(144.0).clip_rounded(12.0).fill(look.c.background);
        let window = window.border(1.0, fade(ink, 0.1)).child(bar);
        col().w_full().h_full().center().fill(look.sheet()).child(window)
    });
}

fn main() {
    snapshot::run(&[
        ("whats-new", picture),
        ("whats-new-bar", picture_bar),
        ("start", start),
        ("start-no-row", |app| {
            start(app);
            app.part_mut::<Row>().0.clear();
        }),
        ("start-remote", |app| {
            start(app);
            let ada = ui_base::servers::fixture::server("ada", json!({}));
            app.machines.servers.list.push(ada);
            app.note_session(ID, "ada");
        }),
        ("start-bot", |app| {
            start(app);
            app.nav.session = Some("bot-chat".into());
            app.store
                .sessions
                .iter_mut()
                .filter(|i| i.session_id == "working")
                .for_each(|i| {
                    i.parent_session_id = Some("bot-chat".into());
                });
            event(app, "browser_tabs", json!({ "sessionId": "bot-chat", "tabs": [] }));
            app.nav.view = View::Browser;
            app.stage((860.0, 640.0), |app| sheet(app, Place::View(View::Browser, "bot-chat")));
        }),
        ("open-failed", |app| {
            start(app);
            web(app)
                .errors
                .insert(ID.into(), "Could not start the browser: the profile is in use.".into());
        }),
        ("page", |app| page(app, json!({}))),
        ("loading-light", |app| {
            page(app, json!({ "loading": true, "background": "rgb(250, 250, 250)" }));
        }),
        ("loading-dark", |app| {
            page(
                app,
                json!({ "loading": true, "background": "rgb(13, 17, 23)", "canGoForward": true }),
            );
        }),
        ("suggestions", |app| {
            page(app, json!({}));
            let visits = serde_json::from_value(data()["history"].clone()).expect("visits");
            let pane = Pane {
                session: ID.into(),
                tab: None,
            };
            let field = Field {
                focused: true,
                highlight: Some(1),
                visits,
                width: 640.0,
                ..Default::default()
            };
            web(app).fields.insert(pane.key(), field);
            web(app).set_draft(&pane, Some("e".into()));
        }),
        ("device-iphone", |app| {
            page(app, json!({}));
            size(app, "iphone-se", 375, 667);
        }),
        ("device-saved-delete", |app| {
            app.prefs.set(
                "ade.browserDevices",
                json!([{ "id": "custom-1", "label": "Kiosk", "width": 600, "height": 480 }]),
            );
            page(app, json!({}));
            size(app, "custom-1", 600, 480);
            web(app).sizes.deleting = Some(format!("size/{ID}/custom-1"));
        }),
        ("device-responsive", |app| {
            page(app, json!({}));
            web(app).set_responsive(ID);
        }),
        ("device-menu", |app| {
            app.prefs.set(
                "ade.browserDevices",
                json!([{ "id": "custom-1", "label": "Kiosk", "width": 600, "height": 480 }]),
            );
            page(app, json!({}));
            size(app, "iphone-se", 375, 667);
            let id = format!("browser/{ID}/device");
            app.open_menu(id.clone(), At::Key(id, Side::Bottom));
        }),
        ("profile-menu", |app| {
            page(app, json!({}));
            let id = format!("browser/{ID}/profile");
            app.open_menu(id.clone(), At::Key(id, Side::Bottom));
        }),
        ("terminal-places", |app| {
            start(app);
            let task = TerminalPlace::Task {
                server: "ada".into(),
                session: "idle".into(),
                title: "Why does the sidebar jump when a pull request merges".into(),
                working: true,
            };
            let turns = &mut app.part_mut::<Row>().0;
            turns.push(Turn::Terminal(task));
            turns.push(Turn::Terminal(TerminalPlace::Machine { server: "ada".into() }));
            let card = format!("turn/{ID}/Terminal");
            app.open_menu(card.clone(), At::Key(card, Side::Bottom));
        }),
        ("chromium-absent", |app| {
            start(app);
            app.part_mut::<Engine>().chromium = Some(Chromium::Absent);
        }),
        ("chromium-progress", |app| {
            start(app);
            app.part_mut::<Engine>().chromium = Some(Chromium::Downloading {
                received: 46_900_000,
                total: 110_000_000,
            });
        }),
        ("chromium-failed", |app| {
            start(app);
            app.part_mut::<Engine>().chromium = Some(Chromium::Failed {
                message: "Could not download Chromium: the connection was reset.".into(),
            });
        }),
        ("stopped", |app| {
            page(
                app,
                json!({ "error": "net::ERR_CONNECTION_REFUSED", "url": "http://localhost:4000/" }),
            );
            app.now += 3 * 60_000;
        }),
        ("ask-alert", |app| {
            ask(app, said(DialogKind::Alert, "Your changes were saved.", false))
        }),
        ("ask-confirm-again", |app| {
            ask(
                app,
                said(DialogKind::Confirm, "Delete “Launch plan”? You can't undo this.", true),
            );
            web(app).prompts.get_mut(&1).expect("the question").form.stop = true;
        }),
        ("ask-prompt", |app| {
            ask(app, said(DialogKind::Prompt, "Name this board", false));
            let form = &mut web(app).prompts.get_mut(&1).expect("the question").form;
            form.text = TextEdit::new("Launch plan");
            form.text.focused = true;
        }),
        ("ask-long", |app| {
            let line = "This page has a great deal to say before it lets anybody go on.\n";
            ask(app, said(DialogKind::Confirm, &line.repeat(14), false));
        }),
        ("ask-leave", |app| ask(app, said(DialogKind::Leave, "", false))),
        ("ask-password", |app| ask(app, password(false))),
        ("ask-password-again", |app| {
            ask(app, password(true));
            let form = &mut web(app).prompts.get_mut(&1).expect("the question").form;
            form.user = TextEdit::new("ada");
            form.password = TextEdit::new("hunter2");
        }),
        ("ask-camera", |app| {
            ask(
                app,
                Ask::Permission {
                    origin: "http://localhost:3000".into(),
                    kinds: vec![PermissionKind::Camera, PermissionKind::Microphone],
                },
            );
        }),
        ("ask-narrow", |app| {
            ask(
                app,
                Ask::Permission {
                    origin: "https://meet.staging.acme-internal.dev".into(),
                    kinds: vec![PermissionKind::ClipboardRead],
                },
            );
            app.stage((360.0, 480.0), |app| sheet(app, Place::View(View::Browser, ID)));
        }),
        ("closed-pane", |app| {
            page(app, json!({}));
            app.stage((420.0, 640.0), |app| sheet(app, Place::WebPane(ID, 9)));
        }),
        ("split-pane", |app| {
            page(app, json!({}));
            app.stage((420.0, 640.0), |app| sheet(app, Place::WebPane(ID, 1)));
        }),
        ("recording", |app| {
            page(app, json!({}));
            event(app, "browser_recording", json!({ "sessionId": ID, "tab": 1 }));
            app.now += 83_000;
        }),
        ("driven-tab", |app| {
            page(app, json!({}));
            event(app, "browser_driven", json!({ "run": 1, "tab": 1, "verb": "click" }));
            app.stage((420.0, 80.0), |app| {
                let own = app.tabs(View::Browser, ID).unwrap_or_default().into_iter().next();
                let own = own.expect("the page");
                let ink = app.look().c.foreground;
                let label = text(own.label).font(type_::UI).color(ink);
                let tab = row()
                    .key("tab")
                    .w(200.0)
                    .h(28.0)
                    .px(8.0)
                    .gap(6.0)
                    .items_center()
                    .radius(radius::MD)
                    .fill(app.look().c.card)
                    .child(own.icon)
                    .child(label)
                    .children(own.overlay);
                row().padding(24.0).child(tab)
            });
        }),
        ("settings-profiles", |app| settings(app)),
        ("settings-new", |app| {
            settings(app);
            let n = app.part_mut::<Naming>();
            n.of = Some(String::new());
            n.from = "work".into();
            n.error = Some("There is already a profile called Work.".into());
            n.edit = TextEdit::new("Work");
        }),
        ("settings-copy-from", |app| {
            settings(app);
            app.part_mut::<Naming>().of = Some(String::new());
            app.open_menu(COPY_FROM, At::Key(COPY_FROM.into(), Side::Bottom));
        }),
        ("settings-rename-delete", |app| {
            settings(app);
            let n = app.part_mut::<Naming>();
            n.of = Some("work".into());
            n.edit = TextEdit::new("Work");
            n.confirming = Some("p-7f3a".into());
        }),
        ("settings-extensions", |app| {
            settings(app);
            extensions(app);
            app.part_mut::<Adding>().removing = Some(BITWARDEN.into());
        }),
        ("settings-extension-asks", |app| {
            settings(app);
            extensions(app);
            let adding = app.part_mut::<Adding>();
            (adding.pasting, adding.review) = (true, Some(review()));
        }),
        ("settings-extension-link", |app| {
            settings(app);
            extensions(app);
            app.part_mut::<Adding>().pasting = true;
        }),
        ("settings-extension-more", |app| {
            settings(app);
            extensions(app);
            let more = format!("extensions/{BITWARDEN}/more");
            app.open_menu(&more, At::Key(more.clone(), Side::Bottom));
        }),
        ("settings-extension-details", |app| {
            settings(app);
            extensions(app);
            app.part_mut::<Adding>().details = Some(BITWARDEN.into());
        }),
        ("settings-extension-details-remove", |app| {
            settings(app);
            extensions(app);
            let adding = app.part_mut::<Adding>();
            (adding.details, adding.removing) = (Some(BITWARDEN.into()), Some(BITWARDEN.into()));
        }),
        ("store-page", |app| {
            page(app, json!({ "url": STORE_PAGE }));
            extensions(app);
            web(app).extensions.pop();
        }),
        ("store-page-asks", |app| {
            page(app, json!({ "url": STORE_PAGE }));
            extensions(app);
            web(app).extensions.pop();
            let adding = app.part_mut::<Adding>();
            (adding.review, adding.at) = (Some(review()), Some(ID.into()));
        }),
        ("extensions-menu", |app| {
            page(app, json!({}));
            extensions(app);
            let menu = format!("browser/{ID}/extensions");
            app.open_menu(&menu, At::Key(menu.clone(), Side::Bottom));
        }),
    ]);
}

fn review() -> Review {
    Review {
        name: "1Password – Password Manager".into(),
        version: "8.12.51.2".into(),
        icon: data()["extensionIcons"]["aeblfdkhhhdcdjpifhhbdiojplfjncoa"]
            .as_str()
            .map(String::from),
        access: vec![
            "Read and change all your data on all websites".into(),
            "Talk to apps on this computer".into(),
        ],
        works: true,
        ..Review::default()
    }
}

fn extensions(app: &mut App) {
    let one = |id: &str, name: &str, version: &str, on: bool| {
        let options = Some(format!("chrome-extension://{id}/options.html"));
        let icon = data()["extensionIcons"][id].as_str().map(String::from);
        Extension {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            icon,
            on,
            options,
            access: vec![
                "Read and change all your data on all websites".into(),
                "Talk to apps on this computer".into(),
            ],
            size: 34_700_000,
            pinned: id.starts_with("nng"),
            ..Extension::default()
        }
    };
    web(app).extensions = vec![
        one(
            "ddkjiahejlhfcafbddmgiahcphecmpfh",
            "uBlock Origin Lite",
            "2026.1228.1533",
            true,
        ),
        one(BITWARDEN, "Bitwarden Password Manager", "2026.11.3", true),
        one(
            "aeblfdkhhhdcdjpifhhbdiojplfjncoa",
            "1Password – Password Manager",
            "8.12.51.2",
            false,
        ),
    ];
}

/// The page with a question of its own.
fn ask(app: &mut App, ask: Ask) {
    page(app, json!({}));
    let asked = Asked { id: 1, ask, live: true };
    let form = Form::default();
    web(app).prompts.insert(1, Open { asked, form });
}

fn said(kind: DialogKind, message: &str, repeat: bool) -> Ask {
    Ask::Dialog {
        kind,
        origin: "http://localhost:3000".into(),
        message: message.into(),
        given: String::new(),
        repeat,
    }
}

fn password(again: bool) -> Ask {
    Ask::Password {
        host: "staging.acme.dev".into(),
        realm: "Acme staging".into(),
        again,
    }
}

fn settings(app: &mut App) {
    world(app);
    app.stage((640.0, 640.0), |app| {
        let tab = app.draw(Place::SettingsTab("browser")).unwrap_or_else(el);
        col().w_full().padding(24.0).fill(app.look().sheet()).child(tab)
    });
}

fn size(app: &mut App, preset: &str, width: u32, height: u32) {
    let viewport = Viewport {
        preset: preset.into(),
        width,
        height,
    };
    web(app).set_viewport(ID, Some(viewport));
}
