//! `./snap vault`

use ui_base::App;
use ui_base::dray_core::vault::{Keeper::*, VaultState::*};
use ui_base::rune::{El, col};
use ui_base::snapshot::{self, Scene};
use ui_vault::fixture::{fill, machine, refused, sending, vault_is};
use ui_vault::{LOCAL, passphrase_input, unlock_card, unlock_form};

const TASK: &str = "locked-task";
const REMOTE: &str = "remotebox";
const FORM: &str = "card/form";

static SCENES: &[Scene] = &[
    ("locked", |app| {
        remote(app);
        card(app);
    }),
    ("typed", |app| {
        remote(app);
        fill(app, FORM, "correct horse", "");
        card(app);
    }),
    ("unlocking", |app| {
        remote(app);
        fill(app, FORM, "correct horse", "");
        sending(app, FORM);
        card(app);
    }),
    ("wrong", |app| {
        remote(app);
        fill(app, FORM, "wrong horse", "");
        refused(app, FORM, "wrong passphrase");
        card(app);
    }),
    ("focused", |app| {
        remote(app);
        app.stage((560.0, 160.0), |app| {
            let names = ["GITHUB_TOKEN".into()];
            padded(app, unlock_card(app, "card", TASK, &names, true))
        });
    }),
    ("set", |app| {
        unset(app);
        card(app);
    }),
    ("set-short", |app| {
        unset(app);
        fill(app, FORM, "horse", "horse");
        card(app);
    }),
    ("set-differs", |app| {
        unset(app);
        fill(app, FORM, "correct horse", "correct house");
        card(app);
    }),
    ("set-ready", |app| {
        unset(app);
        fill(app, FORM, "correct horse", "correct horse");
        card(app);
    }),
    ("setting", |app| {
        unset(app);
        fill(app, FORM, "correct horse", "correct horse");
        sending(app, FORM);
        card(app);
    }),
    ("keystore", |app| {
        vault_is(app, LOCAL, SecretService, Locked);
        card(app);
    }),
    ("keystore-failed", |app| {
        vault_is(app, LOCAL, SecretService, Locked);
        refused(app, FORM, "the keyring did not answer");
        card(app);
    }),
    // A server that has not said, or has no vault: the plain passphrase card.
    ("unknown", |app| {
        app.stage((560.0, 140.0), |app| {
            padded(app, unlock_card(app, "card", "here", &[], false))
        });
    }),
    ("long", |app| {
        machine(
            app,
            REMOTE,
            "build-box-in-the-basement.internal.example.com-and-more-words-than-the-card-is-wide-by-far",
            TASK,
        );
        vault_is(app, REMOTE, Passphrase, Locked);
        fill(app, FORM, &"long ".repeat(40), "");
        refused(
            app,
            FORM,
            "vault.json could not be read: /home/ada/.dray/secrets/vault.json/with/a/path/longer/than/the/card/is/wide",
        );
        app.stage((360.0, 380.0), |app| {
            let names: Vec<_> = (1..9).map(|n| format!("A_SECRET_WITH_A_LONG_NAME_{n}")).collect();
            padded(app, unlock_card(app, "card", TASK, &names, false))
        });
    }),
    // As a server's row draws it, 384px at most.
    ("row", |app| {
        remote(app);
        app.stage((424.0, 72.0), |app| {
            padded(app, unlock_form(app, "row", REMOTE, false).max_w(384.0))
        });
    }),
    ("field", |app| {
        app.stage((300.0, 72.0), |app| {
            let edit = ui_base::rune::SecretInput::new("correct horse");
            padded(
                app,
                passphrase_input(app.look(), "field", &edit, "Passphrase", Default::default(), |e| {
                    e.label("New vault passphrase")
                }),
            )
        });
    }),
];

fn main() {
    snapshot::run(SCENES);
}

fn remote(app: &mut App) {
    machine(app, REMOTE, REMOTE, TASK);
    vault_is(app, REMOTE, Passphrase, Locked);
}

fn unset(app: &mut App) {
    machine(app, REMOTE, REMOTE, TASK);
    vault_is(app, REMOTE, Passphrase, NoPassphrase);
}

fn card(app: &mut App) {
    app.stage((560.0, 260.0), |app| {
        let names = ["GITHUB_TOKEN".into()];
        padded(app, unlock_card(app, "card", TASK, &names, false))
    });
}

/// On the sheet, as a chat draws it.
fn padded(app: &App, e: El) -> El {
    col().w_full().h_full().padding(20.0).fill(app.look().sheet()).child(e)
}
