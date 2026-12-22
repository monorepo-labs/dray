//! Slack: mention Dray, or one of the user's bots, to start work, and follow
//! it in the thread (#1899). See SLACK-PLAN.md.
//!
//! The Slack app is ours and drayhq.com hears it. The site hands each message
//! to the machine it is for, at a relay address kept for this alone, so it
//! works with Remote access off; what this machine says goes back through the
//! site with the credential its link gave it.

mod api;
mod engine;
mod live;
mod text;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use dray_proto::{CreateSession, Request, Response, SendMessage, SendToBot};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, Notify};

use crate::harness::Harness;
use crate::session::manager;
use crate::{bots, orchestration, org_link, relay, sink::Sink, store, Fail};
use api::{Api, ApiError, Token};
use engine::{Dray, Engine, Started, Want};

/// Emitted when it is turned on or off, or the site takes it up or stops.
const SLACK_CHANGED: &str = "slack_changed";

/// How often what this machine has is looked at, and told on if it moved.
const LOOK: Duration = Duration::from_secs(30);
/// Agents and their models are asked of each CLI, so less often.
const AGENTS_FOR: Duration = Duration::from_secs(10 * 60);
/// Told again however little changed.
const TELL_AGAIN: Duration = Duration::from_secs(6 * 60 * 60);
/// A thread is up to 100,000 characters.
const MAX_BODY: usize = 2_000_000;
/// One request, never kept alive.
const CONNECTION_LIFE: Duration = Duration::from_secs(20);

static CHANGED: Notify = Notify::const_new();
static FEED: Mutex<Option<mpsc::UnboundedSender<(String, Value)>>> = Mutex::new(None);
static NOW: Mutex<Now> = Mutex::new(Now { connected: false, error: None });

#[derive(Clone, PartialEq)]
struct Now {
    connected: bool,
    error: Option<String>,
}

fn stands(connected: bool, error: Option<String>, sink: &Sink) {
    let next = Now { connected, error };
    let moved = std::mem::replace(&mut *NOW.lock().unwrap_or_else(|e| e.into_inner()), next.clone()) != next;
    if moved {
        sink.emit(SLACK_CHANGED, ()).ok();
    }
}

/// Hands one of the server's events on, where Slack has a use for it. Called
/// for every event under the hub's lock, so it only looks and queues.
pub fn poke(event: &str, payload: &Value) {
    let wanted = match event {
        "session_created" => true,
        "agent_event" => matches!(
            payload["payload"]["type"].as_str(),
            Some(
                "user_message" | "assistant_text" | "turn_completed" | "permission_requested" | "questions_asked"
                    | "permission_decided" | "secret_requested"
            )
        ),
        _ => false,
    };
    if !wanted {
        return;
    }
    if let Some(feed) = FEED.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = feed.send((event.to_string(), payload.clone()));
    }
}

/// Keeps Slack's way in open for the server's life, wherever it is turned on.
pub async fn run(sink: Sink) {
    loop {
        let failed = tokio::select! {
            ended = serve(&sink) => ended.err(),
            () = CHANGED.notified() => continue,
        };
        *FEED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let retry = failed.is_some();
        stands(false, failed.map(|e| format!("{e:#}")), &sink);
        tokio::select! {
            () = CHANGED.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(60)), if retry => {}
        }
    }
}

/// Runs until something fails, or returns at once where it is off.
async fn serve(sink: &Sink) -> anyhow::Result<()> {
    if !read_settings().await?.on {
        return Ok(());
    }
    let dir = dir().await?;
    let key: Arc<str> = crate::share::link_key(&dir)?.into();
    let api = Api { site: org_link::site(), token: Token::Linked };
    let engine = Engine::new(api.clone(), Here { sink: sink.clone() }, dir.join("threads.json"));
    let (feed, mut events) = mpsc::unbounded_channel();
    *FEED.lock().unwrap_or_else(|e| e.into_inner()) = Some(feed);

    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let target = listener.local_addr()?.to_string();
    let bridge = relay::Bridge::open(&relay::configured().await, target, dir, "slack".into());
    let hearing = async {
        // Owned here, so turning Slack off drops every open connection too.
        let mut open = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                Ok((stream, _)) = listener.accept() => {
                    open.spawn(hear(stream, key.clone(), engine.clone()));
                }
                Some(_) = open.join_next() => {}
            }
        }
    };
    let events = async {
        while let Some((event, payload)) = events.recv().await {
            engine.dray_event(&event, &payload);
        }
    };
    tokio::select! {
        ended = keep_told(&api, &bridge, &key, sink) => ended,
        () = hearing => Ok(()),
        () = events => Ok(()),
    }
}

/// Tells the site where this machine is and what it has: at first, when that
/// changes, and on waking, which is what tells a thread waiting on it.
async fn keep_told(api: &Api, bridge: &relay::Bridge, key: &str, sink: &Sink) -> anyhow::Result<()> {
    let mut agents = (Value::Null, None::<SystemTime>);
    let mut told = (Value::Null, None::<SystemTime>);
    let mut looked = SystemTime::now();
    let mut status = bridge.status();
    let mut wait = Duration::ZERO;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            Ok(()) = status.changed() => {}
        }
        // By the wall clock, which a sleeping machine's timers don't follow.
        let past = |at: SystemTime, most: Duration| at.elapsed().map_or(true, |gone| gone > most);
        let slept = past(looked, wait + LOOK);
        looked = SystemTime::now();
        wait = LOOK;
        let now = status.borrow_and_update().clone();
        let Some(address) = now.url.filter(|_| now.state == relay::State::Connected) else {
            // Told again once it is back: whatever asked meanwhile got no answer.
            told.1 = None;
            stands(false, now.last_error.or(Some("Connecting to the relay.".into())), sink);
            continue;
        };
        if agents.1.is_none_or(|at| past(at, AGENTS_FOR)) {
            agents = (agents_here(sink).await, Some(SystemTime::now()));
        }
        let mut has = what_it_has().await;
        has["address"] = json!(address);
        has["key"] = json!(key);
        has["agents"] = agents.0.clone();
        if !slept && has == told.0 && told.1.is_some_and(|at| !past(at, TELL_AGAIN)) {
            continue;
        }
        match api.call(reqwest::Method::POST, "/api/slack/machine", &has).await {
            Ok(_) => {
                told = (has, Some(SystemTime::now()));
                stands(true, None, sink);
            }
            Err(e) => {
                told.1 = None;
                let why = match &e {
                    ApiError::Refused(401, _) => "Link this machine to your Dray account first.".into(),
                    ApiError::Refused(404, _) => {
                        // Nothing to hurry for.
                        wait = AGENTS_FOR;
                        "Slack isn't open on drayhq.com yet.".into()
                    }
                    e => e.to_string(),
                };
                stands(false, Some(why), sink);
            }
        }
    }
}

/// The names of what is here to choose from. No path leaves the machine.
async fn what_it_has() -> Value {
    let projects = crate::projects::list_projects().await.unwrap_or_default();
    let bots = bots::list_bots().await.unwrap_or_default();
    json!({
        "projects": projects.iter().map(|p| &p.name).collect::<Vec<_>>(),
        "bots": bots.iter().map(|b| json!({ "id": b.id, "name": b.name })).collect::<Vec<_>>(),
    })
}

async fn agents_here(sink: &Sink) -> Value {
    let mut out = Vec::new();
    for agent in crate::agent_availability(sink.clone()).await.into_iter().filter(|a| a.available) {
        // Those a picker would show first, since the site keeps only so many.
        let mut models = crate::list_models(sink.clone(), Some(agent.harness)).await;
        models.sort_by_key(|m| m.secondary);
        let models: Vec<Value> = models.iter().take(60).map(|m| json!({ "id": m.arg, "label": m.label })).collect();
        out.push(json!({ "id": agent.harness.wire_name(), "label": agent.label, "models": models }));
    }
    out.into()
}

/// One request from the site, which proves itself with this machine's key.
async fn hear<D: Dray>(stream: tokio::net::TcpStream, key: Arc<str>, engine: Arc<Engine<D>>) {
    let service = hyper::service::service_fn(move |req| {
        let (key, engine) = (key.clone(), engine.clone());
        async move {
            let mut answer = hyper::Response::new(Full::new(Bytes::from_static(b"{}")));
            *answer.status_mut() = take(req, &key, &engine).await;
            Ok::<_, Infallible>(answer)
        }
    });
    let served = hyper::server::conn::http1::Builder::new()
        .keep_alive(false)
        .serve_connection(hyper_util::rt::TokioIo::new(stream), service);
    let _ = tokio::time::timeout(CONNECTION_LIFE, served).await;
}

/// Queues what was asked. Answered at once: the thread is told how it goes.
async fn take<D: Dray>(req: hyper::Request<Incoming>, key: &str, engine: &Arc<Engine<D>>) -> hyper::StatusCode {
    use hyper::StatusCode;
    let given = req.headers().get(hyper::header::AUTHORIZATION).map(|h| h.as_bytes()).unwrap_or_default();
    if !same(given, format!("Bearer {key}").as_bytes()) {
        return StatusCode::UNAUTHORIZED;
    }
    let path = req.uri().path().to_string();
    let Ok(body) = Limited::new(req.into_body(), MAX_BODY).collect().await else { return StatusCode::BAD_REQUEST };
    let body = body.to_bytes();
    // Never says what did not read: the body is somebody's words.
    match path.as_str() {
        "/hello" => {}
        "/message" => match serde_json::from_slice(&body) {
            Ok(message) => engine.message(message),
            Err(_) => return StatusCode::BAD_REQUEST,
        },
        "/press" => match serde_json::from_slice(&body) {
            Ok(press) => engine.press(press),
            Err(_) => return StatusCode::BAD_REQUEST,
        },
        _ => return StatusCode::NOT_FOUND,
    }
    StatusCode::OK
}

/// Compared whole, so how long it takes says nothing of the key.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

/// `<home>/slack`: whether it is on, its threads, and its relay address's
/// keys. Cleared from a base image with the relay's own.
async fn dir() -> anyhow::Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join("slack"))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Settings {
    #[serde(default)]
    on: bool,
}

async fn read_settings() -> anyhow::Result<Settings> {
    match tokio::fs::read(dir().await?.join("settings.json")).await {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| anyhow::anyhow!("slack/settings.json does not read: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.into()),
    }
}

/// Where Slack stands on this server.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlackState {
    pub on: bool,
    /// The site has this machine's address and may send it messages.
    pub connected: bool,
    pub error: Option<String>,
}

pub async fn slack_state() -> Result<SlackState, Fail> {
    let on = read_settings().await?.on;
    let Now { connected, error } = NOW.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(SlackState { on, connected: on && connected, error })
}

/// Turns Slack on or off for this machine.
pub async fn slack_turn(on: bool) -> Result<SlackState, Fail> {
    let dir = dir().await?;
    tokio::fs::create_dir_all(&dir).await.map_err(anyhow::Error::from)?;
    store::write_private_atomic(&dir.join("settings.json"), &serde_json::to_vec(&Settings { on }).map_err(anyhow::Error::from)?)
        .map_err(anyhow::Error::from)?;
    CHANGED.notify_one();
    if !on {
        // A site that can't be reached finds the address dead instead.
        let api = Api { site: org_link::site(), token: Token::Linked };
        if let Err(e) = api.call(reqwest::Method::DELETE, "/api/slack/machine", &json!({})).await {
            eprintln!("[slack] turning off: {e}");
        }
    }
    slack_state().await
}

/// This server, reached the way `dray` reaches it, so a task from Slack gets
/// its worktree, defaults, title and sidebar row as any other does.
struct Here {
    sink: Sink,
}

impl Here {
    async fn ask(&self, request: Request) -> Result<Response, String> {
        match orchestration::answer_here(request, &self.sink).await {
            Response::Error { message } => Err(message),
            answer => Ok(answer),
        }
    }
}

impl Dray for Here {
    async fn start(&self, want: &Want, prompt: &str) -> Result<Started, String> {
        let projects = crate::projects::list_projects().await.unwrap_or_default();
        let project = match &want.project {
            // The site offers only what this machine last said it has.
            Some(name) => projects.iter().filter(|p| p.name == *name).max_by(|a, b| a.last_selected.cmp(&b.last_selected)),
            None => projects.iter().max_by(|a, b| a.last_selected.cmp(&b.last_selected)),
        };
        let Some(project) = project else {
            return Err(match &want.project {
                Some(name) => format!("there is no project {name} on this machine any more"),
                None => "there is no project on this machine yet. Add one in Dray, then mention me again".into(),
            });
        };
        let harness = match &want.agent {
            Some(agent) => Some(agent.clone()),
            None => first_agent(&self.sink).await,
        };
        let create = CreateSession {
            prompt: prompt.into(),
            project_path: Some(project.path.clone()),
            harness,
            model: want.model.clone(),
            effort: want.effort.clone(),
            // A project that is a plain folder has nothing to branch.
            no_worktree: !crate::git::is_repo(&project.path).await,
            ..Default::default()
        };
        match self.ask(Request::CreateSession(create)).await? {
            Response::Created { session, .. } => {
                let machine = org_link::state(&self.sink).await.linked.map(|l| format!(" on **{}**", l.server_name));
                Ok(Started { session: session.session_id, place: format!("**{}**{}", project.name, machine.unwrap_or_default()) })
            }
            other => Err(format!("unexpected answer: {other:?}")),
        }
    }

    async fn bot_name(&self, bot: &str) -> Option<String> {
        bots::find_bot(bot).await.ok().map(|b| b.name)
    }

    async fn stands(&self, session: &str) -> bool {
        // An index that would not read says nothing of the task.
        store::get_session_index_item(session).await.map_or(true, |item| item.is_some())
    }

    async fn send(&self, session: &str, prompt: &str) -> Result<(), String> {
        let send = SendMessage { session_id: session.into(), prompt: prompt.into(), from_session_id: None };
        self.ask(Request::SendMessage(send)).await.map(drop)
    }

    async fn chat(&self, bot: &str) -> Option<String> {
        let bot = bots::find_bot(bot).await.ok()?;
        Some(bots::chat_of(&bot).await?.session_id)
    }

    async fn tell_bot(&self, bot: &str, prompt: &str) -> Result<String, String> {
        let send = SendToBot { bot: bot.into(), prompt: prompt.into(), ..Default::default() };
        match self.ask(Request::SendToBot(send)).await? {
            Response::BotSent { bot, .. } => bot.session_id.ok_or_else(|| "its chat did not start".into()),
            other => Err(format!("unexpected answer: {other:?}")),
        }
    }

    async fn busy(&self, session: &str) -> bool {
        manager().turn_in_flight(session).await
    }

    async fn stop(&self, session: &str) -> Result<(), String> {
        manager().interrupt(session, &self.sink).await.map_err(|e| format!("{e:#}"))
    }

    async fn permit(&self, session: &str, request: &str, option: &str) -> Result<(), String> {
        manager().respond_permission(session, request, option, &self.sink).await.map_err(|e| format!("{e:#}"))
    }

    async fn answer(&self, session: &str, request: &str, answers: HashMap<String, String>) -> Result<(), String> {
        manager().answer_questions(session, request, answers, &self.sink).await.map_err(|e| format!("{e:#}"))
    }
}

/// Claude Code where it can run, else the first agent here that can. `None`
/// leaves the refusal, and its words, to the start itself.
async fn first_agent(sink: &Sink) -> Option<String> {
    if crate::binpath::agent_available(Harness::ClaudeCode).await {
        return None;
    }
    crate::agent_availability(sink.clone()).await.into_iter().find(|a| a.available).map(|a| a.harness.wire_name())
}
