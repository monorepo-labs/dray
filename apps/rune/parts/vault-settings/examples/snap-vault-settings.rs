//! `./snap vault-settings`
//!
//! Drawn as `apps/desktop/demo/secrets.html?only=vault` draws the React tab,
//! with its three machines, so the two can be laid side by side.

use part_vault_settings::{Adding, Card, Mode, Row, Secret, State, open_dialog};
use rune::{El, SecretInput, Side, TextEdit, col, row, text};
use serde_json::from_value;
use ui_base::kit::At;
use ui_base::{App, Place, Reply, Value, json, snapshot, type_};
use ui_settings_rows::with_heading;
use ui_vault::{LOCAL, Machines, fixture, hear};

const REMOTE: &str = "remotebox";
const BOAT: &str = "boat-dray";

fn saved(server: &str) -> Value {
    let row = |name: &str, day: &str, always: bool| json!({ "name": name, "modified": format!("{day}T12:00:00Z"), "always": always });
    match server {
        LOCAL => json!([
            row("GITHUB_TOKEN", "2026-11-20", true),
            row("NPM_TOKEN", "2026-11-02", false),
            row("OPENAI_API_KEY", "2026-10-28", false),
        ]),
        REMOTE => json!([
            row("CLOUDFLARE_API_TOKEN", "2026-11-24", false),
            row("DATABASE_URL", "2026-10-30", false),
            row("RESEND_API_KEY", "2026-12-09", false),
        ]),
        _ => json!([]),
    }
}

fn vault(server: &str) -> Value {
    let (keeper, state) = match server {
        LOCAL => ("keychain", "open"),
        REMOTE => ("passphrase", "locked"),
        _ => ("passphrase", "no_passphrase"),
    };
    json!({ "keeper": keeper, "state": state })
}

/// Every machine's half of the wire.
fn answer(cmd: &str, args: &Value) -> Reply {
    let (server, cmd) = match cmd {
        "server_invoke" => (args["server"].as_str(), args["cmd"].as_str()),
        _ => (Some(LOCAL), Some(cmd)),
    };
    let server = server.unwrap_or_default();
    match cmd {
        Some("list_secrets") => Ok(saved(server)),
        Some("vault_status") => Ok(vault(server)),
        _ => Ok(Value::Null),
    }
}

fn page(app: &App) -> El {
    let (tab, heading) = with_heading(|| app.draw(Place::SettingsTab("secrets")));
    let title = text("Vault").color(app.look().c.foreground).font(rune::TextStyle {
        line_height: 28.0,
        tracking: -0.18,
        ..type_::medium(rune::TextStyle::new(18.0, 400.0))
    });
    let head = row()
        .w_full()
        .h(32.0)
        .items_center()
        .child(title)
        .child(ui_base::kit::grow())
        .children(heading.actions);
    let column = col().w(576.0).gap(16.0).child(head).children(tab);
    col()
        .w_full()
        .h_full()
        .padding(32.0)
        .fill(app.look().sheet())
        .child(column)
}

fn alone(app: &mut App) {
    app.use_parts(&[&part_vault_settings::VaultSettings]);
    app.answer_with(&["list_secrets", "vault_status", "server_invoke"], answer);
    app.stage((1200.0, 800.0), page);
}

fn setup(app: &mut App) {
    alone(app);
    for server in [REMOTE, BOAT] {
        fixture::machine(app, server, server, server);
    }
    app.part_mut::<Machines>().servers[1].boat = true;
    for server in [LOCAL, REMOTE, BOAT] {
        set(app, server, vault(server));
        card(app, server).secrets = from_value(saved(server)).ok();
    }
}

fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

fn card<'a>(app: &'a mut App, server: &str) -> &'a mut Card {
    state(app).cards.entry(server.into()).or_default()
}

fn set(app: &mut App, server: &str, status: Value) {
    hear(app, server, "vault_changed", &status);
}

fn unlocked(app: &mut App) {
    setup(app);
    set(app, REMOTE, json!({ "keeper": "passphrase", "state": "open" }));
}

/// `server`'s form open with `typed` in its fields, the one at `at` focused.
fn form(app: &mut App, server: &str, mode: Mode, typed: &[&str], at: Option<usize>) {
    let card = card(app, server);
    card.mode = mode;
    let field = |(i, t): (usize, &&str)| SecretInput::new(*t).focused(at == Some(i));
    card.values = typed.iter().enumerate().map(field).collect();
}

fn menu(app: &mut App, id: &str) {
    app.open_menu(id, At::Key(format!("{id}/more"), Side::Bottom));
}

fn adding(app: &mut App) -> &mut Adding {
    state(app).dialog.as_mut().expect("an open dialog")
}

fn main() {
    snapshot::run(&[
        ("vault", setup),
        ("unlock", |app| {
            setup(app);
            form(app, REMOTE, Mode::Unlock, &[""], Some(0));
        }),
        ("wrong", |app| {
            setup(app);
            form(app, REMOTE, Mode::Unlock, &["nope"], None);
            card(app, REMOTE).error = Some("wrong passphrase".into());
        }),
        ("waiting", |app| {
            setup(app);
            let locked = json!({ "keeper": "passphrase", "state": "locked", "retryAfterMs": 240_000 });
            set(app, REMOTE, locked);
            form(app, REMOTE, Mode::Unlock, &["nope"], None);
        }),
        ("unlocking", |app| {
            setup(app);
            form(app, REMOTE, Mode::Unlock, &["correct horse"], None);
            card(app, REMOTE).busy = true;
        }),
        ("set", |app| {
            setup(app);
            form(app, BOAT, Mode::Set, &["", ""], Some(0));
        }),
        ("set-differs", |app| {
            setup(app);
            form(app, BOAT, Mode::Set, &["correct horse", "correct h"], None);
        }),
        ("change", |app| {
            unlocked(app);
            form(app, REMOTE, Mode::Change, &["", "", ""], None);
        }),
        ("reset", |app| {
            setup(app);
            card(app, REMOTE).mode = Mode::Reset;
        }),
        ("delete", |app| {
            setup(app);
            let row = Row {
                deleting: true,
                ..Row::default()
            };
            card(app, LOCAL).rows.insert("GITHUB_TOKEN".into(), row);
        }),
        ("row-failed", |app| {
            setup(app);
            let row = Row {
                error: Some("GITHUB_TOKEN is not saved here".into()),
                ..Row::default()
            };
            card(app, LOCAL).rows.insert("GITHUB_TOKEN".into(), row);
        }),
        ("menu", |app| {
            setup(app);
            menu(app, "vault-menu/remotebox");
        }),
        ("opened", |app| {
            unlocked(app);
            menu(app, "vault-menu/remotebox");
        }),
        ("rowmenu", |app| {
            setup(app);
            menu(app, "secret-menu/local/GITHUB_TOKEN");
        }),
        ("add", |app| {
            setup(app);
            open_dialog(app, None, None);
        }),
        ("addmenu", |app| {
            setup(app);
            open_dialog(app, None, None);
            app.open_menu("vault-machines", At::Key("secret/machine".into(), Side::Bottom));
        }),
        ("replace", |app| {
            setup(app);
            let npm = Secret {
                name: "NPM_TOKEN".into(),
                ..Secret::default()
            };
            open_dialog(app, Some(LOCAL), Some(npm));
        }),
        ("add-first", |app| {
            setup(app);
            open_dialog(app, Some(BOAT), None);
            let d = adding(app);
            d.name = TextEdit::new("MY-KEY");
            d.value = SecretInput::new("sk-1234567890");
            d.auto = true;
            d.passphrase = SecretInput::new("correct horse");
            d.repeat = SecretInput::new("correct");
        }),
        ("saving", |app| {
            setup(app);
            open_dialog(app, None, None);
            let d = adding(app);
            d.name = TextEdit::new("GITHUB_TOKEN");
            d.value = SecretInput::new("sk-1234567890");
            d.busy = true;
        }),
        ("save-failed", |app| {
            setup(app);
            open_dialog(app, None, None);
            let d = adding(app);
            d.name = TextEdit::new("GITHUB_TOKEN");
            d.value = SecretInput::new("sk-1234567890");
            d.error = Some("the vault on this machine is locked".into());
        }),
        // This Mac alone, as the app draws it today, with nothing saved.
        ("empty", |app| {
            alone(app);
            app.answers(&[("list_secrets", json!([]))]);
            set(app, LOCAL, vault(BOAT));
        }),
        // Nothing answered: no lock, no count, no menu to open.
        ("failed", |app| {
            alone(app);
            app.answers(&[]);
        }),
        // A server from before the vault: its names, and no lock.
        ("old-server", alone),
        ("all-locked", |app| {
            alone(app);
            set(app, LOCAL, vault(REMOTE));
        }),
        ("long", |app| {
            alone(app);
            let name = "A_VERY_LONG_NAME_FOR_A_SECRET_THAT_RUNS_TO_ALL_SIXTY_FOUR_LETTERS";
            let one = json!([{ "name": &name[..64], "modified": "2026-11-20T12:00:00Z", "always": false }]);
            app.answers(&[("list_secrets", one)]);
            set(app, LOCAL, vault(LOCAL));
            card(app, LOCAL).error = Some(
                "could not write /home/ada/.dray/secrets/vault/aVeryLongPathWithNothingToBreakAtAnywhereAlongItsWholeLength/vault.json: no space left on device"
                    .into(),
            );
        }),
    ]);
}
