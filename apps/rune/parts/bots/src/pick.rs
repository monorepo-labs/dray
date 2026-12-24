//! What a new bot's chat runs on: the new-task composer's pick, which its
//! picker changes too.

use rune::Tx;
use serde_json::json;
use ui_base::cloud::LOCAL;
use ui_base::new_task::models_of;
use ui_base::{App, ModelPick};

use crate::server::{CLOUD, call};

/// The pick, narrowed to what `server` can run, as the composer sends it.
pub fn usable_pick(
    app: &mut App,
    server: &str,
    tx: &mut Tx,
    then: impl FnOnce(&mut App, ModelPick, &mut Tx) + Send + 'static,
) {
    let controls = app.store.controls.clone();
    let args = json!({ "harness": controls.harness });
    let at = if server == CLOUD { LOCAL } else { server }.to_string();
    call(app, &at.clone(), "list_models", args, tx, move |app, reply, tx| {
        // One that will not say leaves the pick standing.
        let pick = app.store.pick_on(&controls, &at, &models_of(reply.ok()));
        let on = ModelPick {
            harness: pick.harness,
            model: pick.model,
            effort: pick.effort,
            fast: pick.fast,
        };
        then(app, on, tx);
    });
}
