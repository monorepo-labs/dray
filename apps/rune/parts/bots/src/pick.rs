//! What a new bot's chat runs on: the new-task composer's pick, which its
//! picker changes too.

use rune::Tx;
use serde_json::json;
use ui_base::cloud::LOCAL;
use ui_base::new_task::models_of;
use ui_base::store::Controls;
use ui_base::{App, ModelPick};

use crate::server::{CLOUD, call};

/// `controls`, narrowed to what `server` can run, as the composer sends it, and
/// whether what it was on is free there by its agent's word.
pub fn usable_pick(
    app: &mut App,
    controls: Controls,
    server: &str,
    then: impl FnOnce(&mut App, ModelPick, bool, &mut Tx) + Send + 'static,
) {
    let args = json!({ "harness": controls.harness });
    let at = if server == CLOUD { LOCAL } else { server }.to_string();
    call(app, &at.clone(), "list_models", args, move |app, reply, tx| {
        // One that will not say leaves the pick standing.
        let list = models_of(reply.ok());
        let pick = app.store.pick_on(&controls, &at, &list);
        let free = match controls.model.is_unset() {
            // Its agent picks one of these for itself.
            true => !list.is_empty() && list.iter().all(|m| m.free == Some(true)),
            false => list.iter().any(|m| m.id == controls.model && m.free == Some(true)),
        };
        let on = ModelPick {
            harness: pick.harness,
            model: pick.model,
            effort: pick.effort,
            fast: pick.fast,
        };
        then(app, on, free, tx);
    });
}
