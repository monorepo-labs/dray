//! What Enter does. The store draws a prompt and sends it on its way; this
//! takes it out of its box, and puts it back when it never went
//! (`sendFromComposer` in `App.tsx`).

use rune::Tx;
use ui_attachments as files;
use ui_base::cloud::join_draft;
use ui_base::store::place::LOCAL;
use ui_base::store::{GiveBack, Prompt};
use ui_base::{Action, App, NewTaskBrowser, Start, draft_key, reply, set_reply, take_reply};

use crate::state::{self, Key};
use crate::{MAX_UPLOAD_BYTES, errands};

/// Whether Enter would send what `key`'s composer holds.
pub fn can_send(app: &App, key: &Key) -> bool {
    let session = key.as_deref();
    !app.send_blocked(session)
        && app.send_held(session).is_none()
        && !crate::attach_line::blocks(app, key)
        && (!state::text(app, key).trim().is_empty() || !files::pinned(app, session).is_empty())
}

/// Sends what the box on screen holds. False where there is nothing to send, or
/// something in the way.
pub fn submit(app: &mut App, tx: &mut Tx) -> bool {
    let Some(key) = state::current(app).filter(|key| can_send(app, key)) else {
        return false;
    };
    let attachments = files::files(app, key.as_deref());
    // A file the server would refuse can only fail the send. Its tile says so.
    let server = crate::keys::server(app, &key);
    if server != LOCAL && attachments.iter().any(|f| f.size > MAX_UPLOAD_BYTES) {
        return false;
    }
    let text = state::text(app, &key).trim().to_string();
    let sent = Action::Sent {
        session: key.clone(),
        text: text.clone(),
    };
    app.act(sent, tx);

    let mut prompt = Prompt {
        text,
        attachments,
        ..Prompt::default()
    };
    if let Some(id) = key.as_deref().filter(|id| app.store.session(id).is_some()) {
        prompt.session = Some(id.into());
        prompt.reply_to = take_reply(app, id);
    } else if !starts(app, &mut prompt, tx) {
        return false;
    }
    if server == LOCAL {
        // One started for a machine this composer was on before may still be held.
        let paths: Vec<_> = prompt.attachments.iter().map(|f| f.path.clone()).collect();
        files::forget(app, &paths, tx);
    }
    state::emptied(app, &key, tx);
    files::clear(app, key.as_deref(), tx);
    go(app, prompt, tx);
    true
}

/// Fills in what a new task starts on. False where there is nowhere to start it.
fn starts(app: &mut App, prompt: &mut Prompt, tx: &mut Tx) -> bool {
    let start = app.part::<Start>().cloned().unwrap_or_default();
    let Some(cwd) = app.store.project.clone() else {
        app.store.error = Some("Attach a project first.".into());
        return false;
    };
    let projects = &app.store.projects;
    let remote = projects.iter().any(|p| p.path == cwd && p.remote.is_some());
    let own = || app.cloud.boat_target(projects, Some(&cwd)).is_some() || app.cloud.on_cloud(projects, Some(&cwd));
    prompt.own_machine = remote && own();
    // The tabs opened on the page are the task's.
    let id = app.part_mut::<NewTaskBrowser>().id().to_string();
    prompt.id = Some(id.clone());
    (prompt.branch, prompt.base_ref) = (start.branch, start.base);
    (prompt.use_worktree, prompt.draft) = (start.worktree, start.draft);
    // A task in a project other than the filtered one would land outside the
    // list it was started from, so the filter follows it.
    app.act(Action::Follow(cwd), tx);
    // Before the text goes: an open draft closes here, or the clearing would be
    // saved as its prompt.
    app.act(Action::Sending(id), tx);
    true
}

/// Sends `text` to the session on screen, leaving what is in its box alone.
pub fn prompt(app: &mut App, text: String, tx: &mut Tx) {
    let session = state::current(app).flatten();
    let session = session.filter(|id| app.store.session(id).is_some());
    if session.is_some() {
        let prompt = Prompt {
            session,
            text,
            pressed: true,
            ..Prompt::default()
        };
        go(app, prompt, tx);
    }
}

fn go(app: &mut App, mut prompt: Prompt, tx: &mut Tx) {
    app.cloud.set_cloud_failure(None);
    errands::hold(app, &mut prompt);
    app.chats(|store| store.send(prompt));
    // The page may have moved to the task, whose box takes the next key.
    state::sync(app, tx);
}

/// Hands a prompt's words, files and reply back to the composer they came from.
/// The page a new task was written on puts its words back itself, and a
/// button's never were in one.
pub fn back(app: &mut App, back: &GiveBack, tx: &mut Tx) {
    let prompt = &back.prompt;
    if prompt.pressed {
        return;
    }
    let page_has_it = prompt.id.is_some();
    let key = match &back.to {
        Some(id) => Some(id.clone()),
        None => prompt.draft.as_deref().filter(|_| page_has_it).map(draft_key),
    };
    let there = state::text(app, &key).to_string();
    let words = match () {
        _ if page_has_it || prompt.text.is_empty() => None,
        _ if there.is_empty() => Some(prompt.text.clone()),
        // One of a chat's own goes under what was typed there since.
        _ if back.append && back.to.is_some() => Some(format!("{there}\n{}", prompt.text)),
        _ if back.append => Some(join_draft(&there, &prompt.text)),
        _ => None,
    };
    if let Some(words) = words {
        // A reader still typing goes on where they were, above what came back.
        let kept = !back.taken && !there.is_empty();
        let caret = state::editor(app, &key).filter(|_| kept).map(|e| e.caret());
        state::write(app, &key, words.clone(), tx);
        if let Some((editor, caret)) = state::editor(app, &key).zip(caret) {
            editor.set(words, caret);
            state::tell(app, tx);
        }
    }
    if !prompt.attachments.is_empty() {
        let paths: Vec<_> = prompt.attachments.iter().map(|f| f.path.clone()).collect();
        files::forget(app, &paths, tx);
        files::restore(app, key.as_deref(), prompt.attachments.clone(), tx);
    }
    if let (Some(id), Some(of)) = (&key, &prompt.reply_to)
        && reply(app, id).is_none()
    {
        set_reply(app, id, of.clone());
    }
    if back.taken && state::current(app) == Some(key) {
        state::focus(app, tx);
    }
}
