//! `./snap cloud-bots`

#[path = "../fixtures/far.rs"]
mod far;

use part_cloud_bots::state::{self, Body, CloudTab, Page, Setup};
use rune::{Side, col};
use ui_base::cloud::SignInAgent;
use ui_base::kit::At;
use ui_base::servers::LOCAL;
use ui_base::servers::fixture::server_json;
use ui_base::{App, Place, Reply, Value, fixture, json, snapshot};

/// What a scene answers with. Changed by the scene, then opened on.
struct Site {
    /// `cloud_api`'s own reply.
    account: Reply,
    machines: Value,
    accounts: Value,
    trackers: Value,
    /// The bots on the machine, and on this one.
    cloud_bots: Value,
    here: Value,
}

impl Site {
    /// Paid, with the machine up, signed in and a bot on it.
    fn new() -> Site {
        let world: Value = serde_json::from_str(include_str!("../fixtures/world.json")).expect("the fixture");
        Site {
            account: Ok(world["account"].clone()),
            machines: json!([world["machine"]]),
            accounts: world["signedIn"]["agent_accounts"].clone(),
            trackers: world["signedIn"]["get_integrations"].clone(),
            cloud_bots: json!([world["bots"][0]]),
            here: json!([]),
        }
    }

    /// Paid, with no bot there yet: the steps.
    fn setup() -> Site {
        Site {
            cloud_bots: json!([]),
            ..Site::new()
        }
    }

    /// One field of the account set to something else.
    fn account(mut self, field: &str, value: Value) -> Site {
        if let Ok(account) = &mut self.account {
            account[field] = value;
        }
        self
    }

    fn asleep(mut self) -> Site {
        self.machines[0]["status"] = json!("disconnected");
        self
    }

    /// Nobody signed in to GitHub.
    fn no_github(mut self) -> Site {
        self.trackers["github"] = Value::Null;
        self
    }

    fn bots_here(mut self, n: usize) -> Site {
        let world: Value = serde_json::from_str(include_str!("../fixtures/world.json")).expect("the fixture");
        self.here = world["bots"].as_array().expect("bots")[..n].into();
        self
    }

    fn open(self, app: &mut App) {
        app.use_parts(&[&part_cloud_bots::CloudBots]);
        fixture::world(app);
        app.store.land_bots(self.here.clone());
        let cmds = [
            "cloud_api",
            "account_state",
            "cloud_info",
            "start_cloud_machine",
            "agent_accounts",
            "get_integrations",
        ];
        let (there, machines) = (self.cloud_bots.clone(), self.machines.clone());
        app.answer_with(&cmds, move |cmd, _| match cmd {
            "cloud_api" => self.account.clone(),
            "account_state" => Ok(json!({ "user": { "id": "u" } })),
            "cloud_info" => Ok(json!({ "on": true, "listed": true })),
            "start_cloud_machine" => Err("Couldn't reach Dray Cloud: connection refused".into()),
            "agent_accounts" => Ok(self.accounts.clone()),
            "get_integrations" => Ok(self.trackers.clone()),
            other => Err(format!("no fixture for `{other}`").into()),
        });
        far::answer_far(app, move |cmd, _| match cmd {
            "m1:list_bots" => Ok(there.clone()),
            "m1:create_bot" => Err("No space left on device".into()),
            other => Err(format!("no fixture for `{other}`").into()),
        });
        app.stage((640.0, 764.0), |app| {
            col()
                .w_full()
                .h_full()
                .px(32.0)
                .pt(8.0)
                .fill(app.look().sheet())
                .children(app.draw(Place::SettingsTab("cloud")))
        });
        land(app, machines);
        state::opened(app);
    }
}

fn page(app: &mut App) -> &mut Page {
    app.part_mut::<CloudTab>().page.as_mut().expect("an open page")
}

fn steps(app: &mut App) -> &mut Setup {
    match &mut page(app).body {
        Body::Setup(setup) => setup,
        _ => panic!("the steps are not up"),
    }
}

fn below(app: &mut App, menu: &str, button: &str) {
    app.open_menu(menu, At::Key(button.into(), Side::Bottom));
}

const SKIPPED: &str = "dray.cloudSetup.ghSkipped";

fn main() {
    snapshot::run(&[
        ("signed-out", |app| {
            let mut site = Site::new();
            site.account = Err("signed_out".into());
            site.open(app);
        }),
        ("error", |app| {
            let mut site = Site::new();
            site.account = Err("Couldn't reach drayhq.com: connection refused".into());
            site.open(app);
        }),
        ("intro", |app| {
            let mut site = Site::new().account("plan", Value::Null).account("hours", Value::Null);
            site.machines = json!([]);
            site.open(app);
        }),
        ("intro-waiting", |app| {
            let mut site = Site::new().account("plan", Value::Null);
            site.machines = json!([]);
            site.open(app);
            page(app).plan.busy = true;
        }),
        ("intro-failed", |app| {
            let mut site = Site::new()
                .account("plan", Value::Null)
                .account("payments", json!(false));
            site.machines = json!([]);
            site.open(app);
            page(app).plan.error = Some("Payments are off for now".into());
        }),
        ("plan", |app| Site::new().open(app)),
        ("ending", |app| {
            let mut site = Site::new();
            if let Ok(account) = &mut site.account {
                account["plan"]["ends"] = json!(true);
                account["priceCents"] = json!(1250);
                account["hours"] = json!({ "used": 1204.0, "included": 1000, "extra": 0 });
                account["payments"] = json!(false);
            }
            site.open(app);
            let long = "The payment page didn't open, and the machine it runs on answered with something nobody expected to read";
            page(app).plan.error = Some(long.into());
            page(app).hours_error = Some(long.into());
        }),
        // Words that wrap, and one no line can hold.
        ("long", |app| {
            let mut site = Site::new();
            site.accounts = json!([{ "harness": "claude_code", "accounts": [{
                "label": "Claude", "state": "logged_in",
                "detail": "ada.lovelace@analytical-engines.example.com · Max · The Analytical Engine Company of London and Paris",
            }] }]);
            site.open(app);
            page(app).plan.error = Some(format!(
                "Couldn't open https://pay.example.com/{}",
                "a1b2c3d4".repeat(16)
            ));
        }),
        ("asleep", |app| {
            // Read while up, then off to sleep: the rows keep what it said.
            Site::new().open(app);
            land(app, Site::new().asleep().machines);
        }),
        ("asleep-unknown", |app| {
            Site::new().asleep().open(app);
            app.land_bots("m1", app_bot());
            state::settle(app, true);
        }),
        ("reading", |app| {
            Site::new().open(app);
            if let Body::Machine(signs) = &mut page(app).body {
                signs.all = None;
            }
        }),
        ("hours-menu", |app| {
            Site::new().open(app);
            below(app, "cloud/hours", "cloud/buy-hours");
        }),
        ("agent-menu", |app| {
            Site::new().open(app);
            below(app, "cloud/add-agent", "cloud/add-agent-button");
        }),
        ("starting", |app| {
            Site::setup().asleep().open(app);
            steps(app).start = state::Flow {
                busy: true,
                error: None,
            };
        }),
        ("start-failed", |app| Site::setup().asleep().open(app)),
        ("step-agent", |app| {
            let mut site = Site::setup().no_github();
            site.accounts = json!([]);
            site.open(app);
        }),
        ("step-more", |app| {
            let mut site = Site::setup().no_github();
            site.accounts = json!([]);
            site.open(app);
            below(app, "cloud/add-agent", "cloud/add-agent-button");
        }),
        ("step-long", |app| {
            let mut site = Site::setup().bots_here(4);
            site.accounts = json!([{ "harness": "claude_code", "accounts": [{
                "label": "Claude", "state": "logged_in",
                "detail": "ada.lovelace@analytical-engines.example.com · Max · The Analytical Engine Company of London and Paris",
            }] }]);
            site.open(app);
            steps(app).add.error = Some(format!("Couldn't pack /home/ada/{}", "a1b2c3d4".repeat(16)));
        }),
        ("step-github", |app| Site::setup().no_github().open(app)),
        ("step-skipped", |app| {
            Site::setup().no_github().open(app);
            app.prefs.set(SKIPPED, true);
        }),
        ("step-bot", |app| Site::setup().bots_here(1).open(app)),
        ("step-bots", |app| {
            Site::setup().bots_here(4).open(app);
            state::pick(app, Some("b".into()));
        }),
        ("step-busy", |app| {
            Site::setup().bots_here(2).open(app);
            state::pick(app, Some("a".into()));
            steps(app).add.busy = true;
        }),
        // Its turn runs, so it can't be moved yet.
        ("step-working", |app| {
            Site::setup().bots_here(2).open(app);
            state::pick(app, Some("a".into()));
            let bot = app.store.bots.iter().find(|b| b.id == "a").expect("a bot");
            let home = json!({ "cwd": bot.path, "projectPath": bot.path, "status": "in_progress" });
            let chat = ui_base::store::fixture::session_json("busy", "Developer", "2026-01-01T12:00:00Z", home);
            app.store.land_sessions(json!([chat]));
        }),
        ("step-failed", |app| {
            Site::setup().open(app);
            state::add_bot(app);
        }),
        ("sign-in", |app| {
            Site::new().open(app);
            app.part_mut::<ui_signin::Machines>().call = |app, _, cmd, _, land| {
                let reply = match cmd {
                    "agent_sign_in_choices" => json!({ "options": [], "providers": [] }),
                    "agent_availability" => json!([]),
                    "agent_login_start" => json!({ "url": "https://example.com/login" }),
                    _ => return,
                };
                land(app, Ok(reply), &mut rune::Tx::default());
            };
            state::sign_in(app, SignInAgent::Claude);
        }),
    ]);
}

/// The bot on the machine, as the wire hands it over.
fn app_bot() -> Value {
    let world: Value = serde_json::from_str(include_str!("../fixtures/world.json")).expect("the fixture");
    let mut bot = world["bots"][0].clone();
    bot["path"] = json!(format!("dray://m1{}", bot["path"].as_str().expect("a path")));
    json!([bot])
}

/// The app's list of servers is now `list`, whose fixture names only what the page reads.
fn land(app: &mut App, list: Value) {
    let list = list.as_array().into_iter().flatten();
    let list: Vec<_> = list
        .map(|m| server_json(m["id"].as_str().expect("an id"), m.clone()))
        .collect();
    app.heard_from(LOCAL, "servers_changed", json!(list), &mut rune::Tx::default());
    if app.machines.servers.connected("m1") {
        app.heard_from("m1", "live_state", json!({}), &mut rune::Tx::default());
    }
}
