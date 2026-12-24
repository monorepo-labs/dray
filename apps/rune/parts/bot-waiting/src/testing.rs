//! A bot's chat with tasks under it, for the tests that drive the part whole.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::{Cx, Env, Mods, Runtime, col};
use ui_base::store::fixture::session_json;
use ui_base::{Action, Answer, Page, Reply, Wire, fixture};

use super::*;
use ui_base::json;

pub const BOT: &str = "bot-chat";
/// Every task last moved here, long before the snapshot's noon.
pub const MOVED: &str = "2026-01-01T11:00:00Z";

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// Stands for the parts this one hands an action to.
struct Ears;

#[derive(Default)]
struct Heard(Vec<Action>);

impl Part for Ears {
    fn id(&self) -> &'static str {
        "ears"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Heard>().0.push(action.clone());
        true
    }
}

/// The app, and every call made of its server but the pull requests' own.
pub struct World {
    pub app: App,
    asked: Asked,
    replies: HashMap<String, Reply>,
    rows: Vec<Value>,
    marks: Vec<Value>,
}

pub fn merged(mut into: Value, more: Value) -> Value {
    if let (Some(into), Value::Object(more)) = (into.as_object_mut(), more) {
        into.extend(more);
    }
    into
}

impl World {
    /// Tasks by id, each with what its index entry adds and its pull request's
    /// mark, `null` for none. The bot's server is too old to judge them.
    pub fn new(tasks: &[(&str, Value, Value)]) -> World {
        let mut app = App::with_parts(&[&Ears, &BotWaiting, &ui_prs::PrData]);
        fixture::world(&mut app);
        let chat = json!({ "cwd": "/home/ada/.dray/bots/developer" });
        let mut world = World {
            app,
            asked: Asked::default(),
            replies: HashMap::new(),
            rows: vec![session_json(BOT, "Developer", MOVED, chat)],
            marks: Vec::new(),
        };
        for (n, (id, more, pr)) in tasks.iter().enumerate() {
            let own = json!({
                "projectPath": fixture::DRAY, "cwd": fixture::DRAY, "parentSessionId": BOT,
                "branch": format!("b-{id}"), "worktreeName": null, "created": format!("2026-01-01T10:{:02}:00Z", 59 - n),
            });
            world.rows.push(session_json(id, id, MOVED, merged(own, more.clone())));
            if pr.is_object() {
                let mark = json!({
                    "number": 7 + n, "url": format!("https://github.com/o/r/pull/{}", 7 + n),
                    "headRefName": format!("b-{id}"), "isDraft": false, "state": "OPEN",
                    "checksState": "CLEAR", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
                    "reviewDecision": null,
                });
                world.marks.push(merged(mark, pr.clone()));
            }
        }
        for (cmd, reply) in [
            ("bot_stalls", Err(json!("unknown command `bot_stalls`"))),
            ("viewed_elsewhere", Ok(json!(false))),
            ("island_running", Ok(json!(false))),
            ("dismiss_question", Ok(Value::Null)),
            // A connect reads these again, and a refusal empties the list.
            ("list_bots", Ok(json!(world.app.store.bots))),
        ] {
            world.replies.insert(cmd.into(), reply);
        }
        world.app.store.land_sessions(json!(world.rows));
        (world.app.nav.page, world.app.nav.session) = (Page::Task, Some(BOT.into()));
        world.wire();
        world
    }

    /// Answers `cmd` with this from now on.
    pub fn answers(&mut self, cmd: &str, reply: Reply) {
        self.replies.insert(cmd.into(), reply);
        self.wire();
    }

    fn wire(&mut self) {
        let mut all: Vec<(String, Reply)> = self.replies.clone().into_iter().collect();
        all.push(("pr_marks".into(), Ok(json!(self.marks))));
        let answer = |(cmd, reply): (String, Reply)| {
            let (log, name) = (self.asked.clone(), cmd.clone());
            let answer = move |args: &Value| {
                if !["pr_marks", "bot_stalls", "list_bots"].contains(&name.as_str()) {
                    log.lock().unwrap().push((name.clone(), args.clone()));
                }
                reply.clone()
            };
            (cmd, Arc::new(answer) as Answer)
        };
        let wire = Wire::fixture(all.into_iter().map(answer).collect());
        self.app.fixture_wire(wire);
    }

    /// Changes a task's own entry, as `session_changed` does.
    pub fn change(&mut self, id: &str, more: Value) {
        let row = self.rows.iter_mut().find(|r| r["sessionId"] == id).expect("a row");
        *row = merged(row.take(), more);
        let row = row.clone();
        self.event("session_changed", &row);
    }

    /// Changes a pull request, and reads them again.
    pub fn mark(&mut self, id: &str, more: Value) {
        let head = format!("b-{id}");
        let mark = self
            .marks
            .iter_mut()
            .find(|m| m["headRefName"] == head)
            .expect("a mark");
        *mark = merged(mark.take(), more);
        self.wire();
        ui_prs::refresh(&mut self.app);
    }

    pub fn event(&mut self, name: &str, payload: &Value) {
        self.app.server_event(name, payload.clone(), &mut Tx::default());
    }

    /// Judges now, and again as if `minutes` had gone by.
    pub fn wait(&mut self, minutes: i64) {
        self.look();
        self.app.now += minutes * 60_000;
        self.look();
    }

    pub fn look(&mut self) {
        watch::look(&mut self.app, &mut Tx::default());
    }

    /// The calls made since last asked, those of `cmd`.
    pub fn sent(&self, cmd: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
    }

    pub fn log(&self) -> Log {
        Log(self.asked.clone())
    }
}

/// The calls, once the app itself has gone into a [`Runtime`].
pub struct Log(Asked);

impl Log {
    pub fn cmds(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(c, _)| c.clone()).collect()
    }

    pub fn last(&self) -> (String, Value) {
        self.0.lock().unwrap().last().cloned().expect("a call")
    }
}

/// What the other parts were asked.
pub fn heard(app: &App) -> Vec<Action> {
    app.part::<Heard>().map_or(Vec::new(), |h| h.0.clone())
}

fn view(app: &App, cx: &mut Cx<App>) -> El {
    // As the window has it: Return presses what the keyboard is on.
    cx.web_focus();
    let chat = app.nav.session.as_deref().unwrap_or_default();
    let foot = app.draw(Place::Waiting(chat));
    let above = app.draw(Place::AboveComposer(Some(chat)));
    col()
        .w_full()
        .h_full()
        .children(foot)
        .children(above)
        .children(app.take_layer())
}

/// The card on screen, with its app judged once.
pub fn drive(mut world: World) -> Runtime<App> {
    world.look();
    let mut rt = Runtime::new(world.app, view, (760.0, 700.0), Env::new(true, 1.0));
    // The app's own tick, which passes on what the store has to say.
    rt.poll = ui_base::offscreen(App::with_parts(&[])).poll;
    rt.frame(0.0);
    rt
}

pub fn hold(rt: &mut Runtime<App>, cmd: bool) {
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { cmd, ..Mods::default() }));
}
