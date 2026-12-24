//! `./snap tracker-settings`

use part_tracker_settings::{TrackerSettings, scene};
use ui_base::snapshot::{self, WAITING};
use ui_base::{App, Place, Value, json};
use ui_issues::{set_issue_tracker, show_page, tracker_of_id};

const VIEWS: &str = include_str!("../fixtures/views.json");
const LISTINGS: &str = include_str!("../fixtures/listings.json");

/// One of the fixture's accounts or plugins.
fn held(name: &str) -> Value {
    let views: Value = serde_json::from_str(VIEWS).expect("views.json");
    views[name].clone()
}

fn plugin(name: &str, account: bool) -> Value {
    let mut plugin = held(name);
    if account {
        plugin["account"] =
            json!({ "tracker": name, "userId": "u2", "userName": "Maya Kowalski", "orgName": "acme.example" });
    }
    plugin
}

fn view(more: Value) -> Value {
    let mut view = json!({ "linear": null, "github": null, "gitlab": null, "gitlabReading": false, "off": [], "on": [], "plugins": [] });
    let more = more.as_object().expect("an object").clone();
    view.as_object_mut().expect("an object").extend(more);
    view
}

fn start(app: &mut App, signed_in: Value) {
    app.use_parts(&[&TrackerSettings]);
    let listings: Value = serde_json::from_str(LISTINGS).expect("listings.json");
    app.replies(&[
        ("plugin_listings", Ok(listings)),
        ("get_integrations", Ok(signed_in)),
        ("connect_linear", WAITING),
        ("list_issues_page", Err(json!({ "kind": "unauthorized" }))),
    ]);
    scene::read(app);
}

/// Settings' tab, at the width its column has.
fn settings(app: &mut App, signed_in: Value) {
    start(app, signed_in);
    app.stage((608.0, 720.0), |app| {
        let tab = app.draw(Place::SettingsTab("integrations")).unwrap_or_else(rune::el);
        rune::col()
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(app.look().sheet())
            .child(tab)
    });
}

fn first(app: &mut App, signed_in: Value) {
    start(app, signed_in);
    app.stage((760.0, 560.0), |app| {
        let page = app.draw(Place::FirstTracker).unwrap_or_else(rune::el);
        rune::col().w_full().h_full().fill(app.look().sheet()).child(page)
    });
}

fn switch(app: &mut App, signed_in: Value) {
    start(app, signed_in);
    app.stage((420.0, 340.0), |app| {
        rune::col()
            .w_full()
            .h_full()
            .padding(16.0)
            .items_start()
            .fill(app.look().sheet())
            .children(app.draw(Place::TrackerSwitch))
    });
}

/// Four on Issues, one of them GitHub signed out since, and Trello behind its listing.
fn busy_reader() -> Value {
    view(json!({
        "linear": held("linear"), "gitlab": held("gitlab"), "on": ["github", "gitlab"],
        "plugins": [plugin("jira", true), plugin("trello", false)],
    }))
}

fn connect(app: &mut App, id: &str) {
    start(
        app,
        view(json!({ "plugins": [plugin("trello", false), plugin("jira", false)] })),
    );
    // The whole window, which is what the dialog sits in the middle of.
    app.stage((1200.0, 800.0), |app| {
        let tab = app.draw(Place::SettingsTab("integrations")).unwrap_or_else(rune::el);
        rune::col()
            .w_full()
            .h_full()
            .padding(16.0)
            .fill(app.look().sheet())
            .child(tab.w(576.0))
    });
    scene::connect(app, id);
}

const LONG: &str = "Jira: Too many requests. Try again in 30 seconds, or make a new token at https://acme.example/tokens and paste it whole.";

fn main() {
    snapshot::run(&[
        ("default", |app| settings(app, busy_reader())),
        // The React demo page's "Jira, 312 issues", to lay beside it.
        ("demo", |app| {
            // From a folder there, so nothing counts its installs.
            let mut trello = plugin("trello", false);
            trello["listed"] = Value::Null;
            settings(
                app,
                view(json!({
                    "linear": held("linear"), "github": held("github"), "on": ["github"],
                    "plugins": [plugin("jira", true), trello],
                })),
            )
        }),
        ("asking", |app| {
            settings(app, busy_reader());
            scene::asking(app, "on/linear");
            scene::asking_plugin(app, "on/jira");
            scene::asking_plugin(app, "offer/trello");
        }),
        ("errors", |app| {
            settings(app, busy_reader());
            scene::failed(
                app,
                "on/linear",
                "Dray is still finishing its update. Try again once no agent is working.",
            );
            scene::failed(app, "on/jira", LONG);
            scene::busy_plugin(app, "offer/trello");
        }),
        ("long", |app| {
            let mut jira = plugin("jira", true);
            jira["name"] =
                "Jira for the whole of the engineering organisation and everyone who files bugs with it".into();
            jira["account"]["orgName"] = "a-very-long-workspace-name.atlassian.example".into();
            settings(app, view(json!({ "plugins": [jira] })));
        }),
        ("menu", |app| {
            settings(app, busy_reader());
            app.open_menu(
                "plugin/offer/trello",
                ui_base::kit::At::Key("plugin/offer/trello/more".into(), rune::Side::Bottom),
            );
        }),
        ("unread", |app| {
            app.use_parts(&[&TrackerSettings]);
            app.stage((608.0, 200.0), |app| {
                app.draw(Place::SettingsTab("integrations")).unwrap_or_else(rune::el)
            });
        }),
        ("first", |app| {
            first(app, view(json!({ "github": held("github"), "gitlab": held("gitlab") })))
        }),
        ("first-reading", |app| {
            first(app, view(json!({ "gitlabReading": true })))
        }),
        ("first-opened", |app| {
            first(app, view(json!({ "github": held("github") })));
            scene::opened(app);
            scene::busy(app, "first/github");
        }),
        ("switch", |app| switch(app, view(json!({ "linear": held("linear") })))),
        ("switch-menu", |app| {
            switch(app, busy_reader());
            set_issue_tracker(app, tracker_of_id("jira"));
            // Whose read of its issues is turned down.
            show_page(app, true);
            app.open_menu(
                "tracker-switch",
                ui_base::kit::At::Key("tracker-switch".into(), rune::Side::Bottom),
            );
        }),
        ("connect-linear", |app| connect(app, "linear")),
        ("connect-refused", |app| {
            connect(app, "linear");
            scene::typed(app, "key", "lin_api_bad");
            scene::refuse_form(app, "That token was refused. Make a new one and paste it whole.");
        }),
        ("connect-checking", |app| {
            connect(app, "linear");
            scene::typed(app, "key", "lin_api_good");
            scene::checking(app);
        }),
        ("connect-waits", |app| connect(app, "trello")),
        ("connect-filled", |app| {
            connect(app, "trello");
            scene::typed(app, "apiKey", "a1b2c3");
        }),
        ("connect-cli", |app| connect(app, "github")),
        ("connect-cli-refused", |app| {
            connect(app, "gitlab");
            scene::refuse_cli(app, "Not signed in to GitLab yet.");
        }),
        ("connect-add", |app| connect(app, "asana")),
        ("connect-adding", |app| {
            connect(app, "asana");
            scene::adding(app);
        }),
        ("connect-add-failed", |app| {
            connect(app, "asana");
            scene::refuse_add(
                app,
                "asana moved on since you looked. Refresh the marketplace and try again.",
            );
        }),
    ]);
}
