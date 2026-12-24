//! `./snap sign-in`: every page of the gate.

use ui_base::{App, Place, Value, json, snapshot};

/// Launches the gate on what the server answers `account_state` with, after `before`.
fn gate(app: &mut App, state: Value, before: fn(&mut App)) {
    app.use_parts(&[&part_sign_in::SignIn]);
    app.answers(&[("account_state", state)]);
    before(app);
    part_sign_in::launch(app);
    app.stage((1200.0, 800.0), |app| app.draw(Place::Cover).unwrap_or_else(rune::el));
}

fn last_used(app: &mut App, method: &str) {
    app.prefs.set("dray.lastSignInMethod", method);
}

fn main() {
    snapshot::run(&[
        ("first", |app| gate(app, json!({}), |_| {})),
        // Before the server has answered.
        ("empty", |app| {
            gate(app, json!({}), |_| {});
            part_sign_in::stand(app);
        }),
        ("email-off", |app| {
            gate(app, json!({ "emailOff": true }), |app| last_used(app, "github"));
        }),
        ("revoked", |app| {
            gate(app, json!({}), |app| {
                app.prefs.set("dray.signedIn", "1");
                last_used(app, "google");
            });
        }),
        ("required", |app| {
            gate(app, json!({}), |app| app.prefs.set("dray.signInRequired", "1"));
        }),
        ("offline", |app| {
            gate(app, json!({ "error": "offline", "emailOff": true }), |app| {
                last_used(app, "github")
            });
        }),
        ("offline-required", |app| {
            gate(app, json!({ "error": "offline" }), |app| {
                app.prefs.set("dray.signInRequired", "1");
            });
        }),
        ("failed", |app| gate(app, json!({ "error": "timed_out" }), |_| {})),
        ("failed-long", |app| {
            let error = "Couldn't reach drayhq.com: error sending request for url (https://drayhq.com/api/app/token): connection closed before message completed, and the local server could not write account.json";
            gate(app, json!({ "error": error }), |app| {
                app.prefs.set("dray.signInRequired", "1");
            });
        }),
        ("waiting", |app| gate(app, json!({ "signingIn": "github" }), |_| {})),
        ("finishing", |app| {
            gate(app, json!({ "signingIn": "email", "finishing": true }), |_| {});
        }),
        // Under the `lg` breakpoint, at the window's narrowest, with four cards.
        ("narrow", |app| {
            gate(app, json!({ "error": "offline", "emailOff": true }), |app| {
                last_used(app, "email")
            });
            app.stage((720.0, 480.0), |app| app.draw(Place::Cover).unwrap_or_else(rune::el));
        }),
    ]);
}
