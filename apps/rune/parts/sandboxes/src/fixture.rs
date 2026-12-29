//! Boat connected on this machine, as its server answers, for the tests and scenes.

#[cfg(test)]
use ui_base::json;
use ui_base::{App, Reply, Value};

/// What one command is answered with, by its arguments.
pub type AnswerTo = fn(&Value) -> Reply;

/// Has the server answer each command by its own function, and no other.
pub fn answers_by(app: &mut App, answers: &[(&'static str, AnswerTo)]) {
    let all = answers.to_vec();
    let names: Vec<_> = all.iter().map(|(cmd, _)| *cmd).collect();
    app.answer_with(&names, move |cmd, args| {
        let (_, answer) = all.iter().find(|(c, _)| *c == cmd).expect("only these are asked");
        answer(args)
    });
}

/// The reader's other servers, as the server list has them.
pub fn servers(app: &App, all: Value) {
    app.cloud
        .set_servers(serde_json::from_value(all).expect("a server list"));
}

#[cfg(test)]
fn account(_: &Value) -> Reply {
    Ok(serde_json::from_str(include_str!("../fixtures/boat_account.json")).expect("a fixture"))
}

/// Every read of the page answers; nothing it can do does.
#[cfg(test)]
pub fn connected_boat(app: &mut App) {
    app.use_parts(&[&crate::Sandboxes]);
    answers_by(
        app,
        &[
            ("sandbox_accounts", |v| {
                Ok(json!([{ "id": "boat", "provider": "boat", "account": account(v)? }]))
            }),
            ("sandbox_plugins", |_| Ok(json!([]))),
            ("sandbox_add", |v| {
                Ok(json!({ "id": "boat", "provider": "boat", "account": account(v)? }))
            }),
            ("boat_account", account),
            ("boat_sign_ins", |_| Ok(json!({}))),
            ("acp_agents", |_| Ok(json!([]))),
            ("boat_home", |_| {
                Ok(json!({ "exists": false, "updating": false, "dray": null, "error": null }))
            }),
            ("boat_sizes", |_| Ok(json!({ "sizes": [], "picked": "" }))),
        ],
    );
}
