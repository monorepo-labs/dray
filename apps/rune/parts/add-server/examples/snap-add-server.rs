//! `./snap add-server`

use part_add_server::{AddServer, scene};
use rune::{El, Tx, col, el, row};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::{Action, App, Place, Reply, ServerAsk, Tailscale, Value, json, snapshot};

const LINE: &str = "ssh root@203.0.113.7";
const TOKEN: &str = "4f1c9a7e2b6d0c3f8a5e1d7b9c2a4f6e";

/// The dialogs over nothing, in a window of React's demo's size.
fn setup(app: &mut App) {
    app.use_parts(&[&AddServer]);
    app.stage((1200.0, 800.0), |_| el().w_full().h_full());
}

fn ask(app: &mut App, ask: ServerAsk) {
    app.act(Action::Server(ask), &mut Tx::default());
}

fn org(id: &str, name: &str) -> LinkedOrg {
    LinkedOrg {
        id: id.into(),
        name: name.into(),
        slug: id.into(),
    }
}

fn add(app: &mut App, orgs: &[(&str, &str)]) {
    setup(app);
    ask(
        app,
        ServerAsk::Add(orgs.iter().map(|(id, name)| org(id, name)).collect()),
    );
}

fn typed(app: &mut App) {
    add(app, &[]);
    scene::type_ssh(app, LINE, "vps");
}

/// An add over SSH that is refused.
fn refused(app: &mut App, message: &str, fix: Value) {
    typed(app);
    scene::replies(
        app,
        &[("add_ssh_server", Err(json!({ "message": message, "fix": fix })))],
    );
    scene::submit(app);
}

fn host_key(app: &mut App) {
    let fix = json!({
        "kind": "trust_host", "host": "203.0.113.7", "keyType": "ED25519",
        "fingerprint": "SHA256:Jq3kYw7c2X0d9p5mO1nqVf8vR4bL6tZ0yHs2eWuA9gk",
    });
    refused(app, "This machine has never connected to 203.0.113.7.", fix);
}

fn survey(os: &str, found: &[&str], git: Option<&str>) -> Reply {
    let tools = [
        ("git", "git"),
        ("gh", "GitHub CLI"),
        ("claude_code", "Claude Code"),
        ("codex", "Codex"),
        ("pi", "pi"),
        ("fx", "fx"),
        ("grok", "Grok Build"),
    ];
    let tools: Vec<_> = tools
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name, "found": found.contains(id) }))
        .collect();
    Ok(json!({ "os": os, "tools": tools, "gitCommand": git }))
}

/// The setup of a server whose survey answers `found`.
fn installs(app: &mut App, found: Reply) {
    setup(app);
    scene::replies(
        app,
        &[
            ("survey_server", found),
            ("install_on_server", Ok(Value::Null)),
            ("set_server_on", Ok(Value::Null)),
            ("list_servers", Ok(json!([{ "id": "vps1", "status": "connected" }]))),
        ],
    );
    ask(
        app,
        ServerAsk::SetUp {
            id: "vps1".into(),
            line: LINE.into(),
            name: "vps".into(),
        },
    );
}

fn picking(app: &mut App) {
    installs(app, survey("Linux", &["git", "codex"], None));
}

const LOG: [&str; 14] = [
    "Downloading dray 0.9.0 for linux-x86_64…",
    "Installed dray to /root/.local/bin/dray",
    "┌  Dray setup",
    "│",
    "◇  Found git, Codex",
    "│",
    "●  Installing GitHub CLI",
    "Get:1 https://cli.github.com/packages stable/main amd64 gh amd64 2.62.0 [12.4 MB]",
    "│",
    "◇  GitHub CLI installed",
    "│",
    "●  Installing Claude Code",
    "Downloading Claude Code…",
    "Claude Code installed to /root/.local/bin",
];

/// Every Tailscale control the Servers tab places, one under another.
fn tailscale(app: &App) -> El {
    let needs = [
        json!({ "kind": "install", "fix": false }),
        json!({ "kind": "install", "fix": true }),
        json!({ "kind": "start", "fix": true }),
        json!({ "kind": "sign_in", "fix": true, "url": null }),
        json!({ "kind": "sign_in", "fix": false, "url": null }),
        json!({ "kind": "https", "url": null }),
        json!({ "kind": "operator", "user": "ada" }),
        json!({ "kind": "taken", "target": "http://127.0.0.1:3000" }),
    ];
    fn draw(app: &App, what: Tailscale) -> El {
        app.draw(Place::Tailscale(what)).unwrap_or_else(el)
    }
    col()
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(12.0)
        .child(row().child(draw(app, Tailscale::Choice("local"))))
        .children(
            needs
                .iter()
                .enumerate()
                .map(|(i, need)| draw(app, Tailscale::Need(&format!("s{i}"), need))),
        )
        .child(row().child(draw(app, Tailscale::Note)))
}

fn main() {
    snapshot::run(&[
        ("add", |app| add(app, &[])),
        ("orgs-two", |app| {
            add(app, &[("a", "Acme"), ("ab", "Personal")]);
        }),
        ("orgs-long", |app| {
            let long = "The Very Long Name Of An Organization That Never Ends Here";
            add(app, &[("a", "Acme"), ("org_acme", long)]);
        }),
        ("orgs-menu", |app| {
            add(
                app,
                &[
                    ("a", "Acme"),
                    ("ab", "Personal"),
                    ("org_acme", "The Very Long Name Of An Organization That Never Ends Here"),
                ],
            );
            app.prefs.set("dray.addServerOrg", "ab");
            app.open_menu(
                "add-server/org",
                ui_base::kit::At::Key("add-server/org".into(), rune::Side::Bottom),
            );
        }),
        ("token", |app| {
            add(app, &[]);
            scene::type_address(app, "100.64.0.12:7317", TOKEN, "studio");
        }),
        ("stages", |app| {
            typed(app);
            scene::adding(app, Some("finding"));
        }),
        ("rekeyed", |app| {
            let said = "203.0.113.7 is answering with a different host key than last time. That can mean someone is in the middle, or that its address now belongs to another machine. If you know why it changed, remove the old key and try again:";
            let command = "ssh-keygen -R 203.0.113.7 -f /Users/you/.ssh/known_hosts";
            refused(app, said, json!({ "kind": "copy", "command": command }));
        }),
        ("password", |app| {
            let said = "203.0.113.7 wants a password. Set up a key first, then try again:";
            refused(
                app,
                said,
                json!({ "kind": "copy", "command": "ssh-copy-id root@203.0.113.7" }),
            );
        }),
        ("unreachable", |app| {
            let said = "Could not reach 203.0.113.7: ssh: connect to host 203.0.113.7 port 22: Operation timed out";
            refused(app, said, Value::Null);
        }),
        ("hostkey", host_key),
        ("hostkey-refused", |app| {
            host_key(app);
            scene::trusting(app, Some("203.0.113.7 no longer answers with that key."));
        }),
        ("hostkey-left", |app| {
            host_key(app);
            scene::leave_key(app);
        }),
        ("looking", |app| {
            picking(app);
            scene::looking(app);
        }),
        ("look-failed", |app| {
            installs(
                app,
                Err(
                    json!({ "message": "Could not reach 203.0.113.7: ssh: connect to host 203.0.113.7 port 22: Operation timed out", "fix": null }),
                ),
            );
        }),
        ("picking", picking),
        ("picking-extras", |app| {
            installs(app, survey("Linux", &["codex"], None));
            scene::toggle(app, "gh");
            scene::toggle(app, "claude_code");
        }),
        ("gitadmin", |app| {
            let command = "sudo sh -c 'apt-get update && apt-get install -y git'";
            installs(app, survey("Linux", &["codex"], Some(command)));
        }),
        ("notlinux", |app| {
            installs(app, survey("Darwin", &["git"], None));
        }),
        ("installing", |app| {
            picking(app);
            scene::installing(app, &LOG[..13]);
        }),
        ("installing-empty", |app| {
            picking(app);
            scene::installing(app, &[]);
        }),
        ("partial", |app| {
            picking(app);
            scene::toggle(app, "gh");
            scene::install(app);
            scene::printed(
                app,
                &[
                    "│",
                    "●  Installing GitHub CLI",
                    "Get:1 https://cli.github.com/packages stable/main amd64 gh amd64 2.62.0 [12.4 MB]",
                    "│",
                    "▲  GitHub CLI did not install: exit status 100",
                    "│",
                    "◇  Server running in the background",
                    "│  The server is running in the background.",
                    "└  In the Dray app, Add server and paste:",
                    "",
                    "   ssh root@203.0.113.7",
                ],
            );
        }),
        ("failed", |app| {
            picking(app);
            scene::replies(
                app,
                &[(
                    "install_on_server",
                    Err(json!({ "message": "The install on 203.0.113.7 did not finish.", "fix": null })),
                )],
            );
            scene::install(app);
            scene::printed(
                app,
                &[
                    LOG[0],
                    LOG[1],
                    LOG[2],
                    LOG[3],
                    LOG[4],
                    LOG[5],
                    "curl: (6) Could not resolve host: dray.sh",
                ],
            );
        }),
        ("connecting", |app| {
            picking(app);
            scene::installing(app, &LOG);
            scene::connecting(app);
        }),
        ("logins", |app| {
            picking(app);
            scene::install(app);
        }),
        ("guide", |app| {
            setup(app);
            scene::guide(app);
        }),
        ("tailscale", |app| {
            app.use_parts(&[&AddServer]);
            app.stage((620.0, 520.0), tailscale);
            scene::pressed(app, "s1", &json!({ "kind": "install", "fix": true }), None);
            scene::pressed(
                app,
                "s2",
                &json!({ "kind": "start", "fix": true }),
                Some("tailscale could not start: exit status 1"),
            );
        }),
    ]);
}
