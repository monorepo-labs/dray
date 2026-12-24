//! What a send waits on another machine for: one made for the task, one that
//! can reach its repository, one woken and handed its files.

use std::sync::Arc;

use rune::Tx;
use ui_attachments as files;
use ui_base::agents::agent_label;
use ui_base::cloud::{CLOUD_NOUN, CloudFailure, OnStep, Placed, place_task};
use ui_base::dray_core::harness::Harness;
use ui_base::store::place::{LOCAL, server_of};
use ui_base::store::{Errand, Prompt, Ran};
use ui_base::{Action, App};

use crate::state::state;

type How = Result<Ran, Option<String>>;

pub fn run(app: &mut App, id: u64, errand: &Errand, tx: &mut Tx) {
    match errand.clone() {
        Errand::Place {
            project,
            harness,
            prompt,
        } => place(app, id, project, harness, &prompt),
        Errand::Reach { pick, prompt } => reach(app, id, pick, &prompt, tx),
        Errand::Wake {
            session,
            server,
            row,
            prompt,
        } => wake(app, id, session, server, row, prompt, tx),
    }
}

fn ran(app: &mut App, id: u64, how: How) {
    app.chats(|store| store.ran(id, how));
}

/// A machine that would not start, wake or clone has a notice of its own.
pub fn failed(app: &mut App, session_id: Option<String>, message: String) {
    let failure = CloudFailure { session_id, message };
    app.cloud.set_cloud_failure(Some(failure));
}

/// Which send this is, from its errand to its end.
fn name(prompt: &Prompt) -> Option<&String> {
    prompt.id.as_ref().or(prompt.session.as_ref())
}

/// Keeps the prompt on disk while a machine wakes or is made, which takes
/// minutes, till [`let_go`] hears how the send ended.
fn hold(app: &mut App, prompt: &Prompt, chat: Option<&str>) {
    let Some(name) = name(prompt).cloned() else { return };
    if !state(app).held.contains_key(&name) {
        let held = app.cloud.hold_through_resume(chat, &prompt.text);
        state(app).held.insert(name, held);
    }
}

/// The send is over, one way or the other.
pub fn let_go(app: &mut App, prompt: &Prompt) {
    if let Some(held) = name(prompt).and_then(|name| state(app).held.remove(name)) {
        app.cloud.let_go(&held);
    }
}

fn place(app: &mut App, id: u64, project: String, harness: Harness, prompt: &Prompt) {
    hold(app, prompt, None);
    let projects = app.store.projects.clone();
    let boat = app.cloud.boat_target(&projects, Some(&project));
    let cloud = app.cloud.clone();
    let step = cloud.clone();
    let on_step: OnStep = Arc::new(move |s| step.set_placing(Some(s)));
    let warm = boat.as_ref().and_then(|b| cloud.take_boat_warm(b, on_step.clone()));
    let (noun, io) = match &boat {
        Some(b) => {
            let noun = format!("{} machine", cloud.sandbox_label(&b.provider));
            (noun, cloud.sandbox_io(&b.provider))
        }
        None => (CLOUD_NOUN.into(), cloud.cloud_io()),
    };
    let remote = projects.into_iter().find(|p| p.path == project).and_then(|p| p.remote);
    let from = server_of(&project).to_string();
    let label = agent_label(app, harness).to_string();
    let carrier = cloud.clone();
    let work = async move {
        let placed = place_task(remote.as_deref(), &*io, on_step, &noun, warm).await;
        let placed = placed.map_err(|e| e.to_string())?;
        if let Err(e) = carrier.carry_agent(harness, &from, &placed.server).await {
            io.drop_machine(&placed.server);
            return Err(format!("Couldn't add {label} on its machine: {e}"));
        }
        Ok(placed)
    };
    app.wait(work, move |app, placed, _| {
        app.cloud.set_placing(None);
        let how = match placed {
            Ok(Placed { path, cloned, .. }) => Ok(Ran::Placed { path, projects: cloned }),
            Err(e) => {
                failed(app, None, e);
                Err(None)
            }
        };
        ran(app, id, how);
    });
}

/// The composer refuses a machine that can't reach the repo, so a refusal here
/// is only a stale answer.
fn reach(app: &mut App, id: u64, pick: String, prompt: &Prompt, tx: &mut Tx) {
    hold(app, prompt, None);
    let server = server_of(&pick).to_string();
    let slug = ui_prs::attach_slug(&pick).unwrap_or_default().to_string();
    let name = app.cloud.server_name(&server);
    let refusal = format!("{name}'s GitHub can't reach {slug}.");
    ui_prs::ask_repo_access(app, &server, &slug, false, tx, move |app, access, _| {
        let blocked = ui_prs::blocks_clone(Some(&access));
        if blocked {
            failed(app, None, refusal);
        }
        ran(app, id, if blocked { Err(None) } else { Ok(Ran::Done) });
    });
}

fn wake(app: &mut App, id: u64, session: String, server: String, row: String, prompt: Prompt, tx: &mut Tx) {
    if !app.cloud.asleep_by_id(&server) {
        return upload(app, id, server, row, prompt, tx);
    }
    let old = prompt.session.as_ref() == Some(&session);
    hold(app, &prompt, old.then_some(&session));
    let resume = app.cloud.resume_boat(&server);
    app.wait(resume, move |app, woke, tx| match woke {
        Ok(()) => upload(app, id, server, row, prompt, tx),
        Err(e) if app.cloud.is_cloud(&server) => {
            if app.nav.session.as_ref() == Some(&session) {
                failed(app, Some(session), format!("Couldn't resume its cloud machine: {e}"));
            }
            ran(app, id, Err(None));
        }
        Err(e) => ran(app, id, Err(Some(e.to_string()))),
    });
}

/// An attachment is a path here, which another machine cannot read, so the send
/// names the copy uploaded as it was pinned, and waits for any still on its way.
fn upload(app: &mut App, id: u64, server: String, row: String, prompt: Prompt, tx: &mut Tx) {
    if server == LOCAL || prompt.attachments.is_empty() {
        return ran(app, id, Ok(Ran::Done));
    }
    let paths: Vec<_> = prompt.attachments.iter().map(|f| f.path.clone()).collect();
    files::wait_for(app, &row, &server, &paths);
    files::upload_all(app, &server, &prompt.attachments, tx, move |app, landed, tx| {
        files::stop_waiting(app, &row);
        if landed.is_ok() {
            files::forget(app, &paths, tx);
        }
        ran(app, id, landed.map(Ran::Uploaded).map_err(Some));
    });
}

/// Where the errands are heard, and what ends what they hold.
pub fn heard(app: &mut App, action: &Action, tx: &mut Tx) -> bool {
    match action {
        Action::Errand(id, errand) => run(app, *id, errand, tx),
        Action::NotPlaced(why) => failed(app, None, why.clone()),
        Action::PromptSent(prompt) | Action::PromptDropped(prompt) => {
            let_go(app, prompt);
            return false;
        }
        _ => return false,
    }
    true
}
