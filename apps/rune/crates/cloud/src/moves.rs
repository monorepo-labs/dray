//! Moving a bot between servers, in the steps the server's `bots/transfer.rs`
//! lists. Noted before the first of them, so a move this app did not see
//! through, because it quit or a link dropped, is finished or undone once both
//! servers answer (#2491).

use std::collections::HashMap;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use chrono::DateTime;
use dray_core::attachments::Attachment;
use dray_core::bots::Bot;
use futures::FutureExt;
use futures::future::{Either, select, try_join};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Answer, Cloud, Error, LOCAL, is_unknown_command};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Move {
    id: String,
    bot: String,
    from: String,
    to: String,
    /// The bot's session on `from`, whose unsent message goes along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
}

const KEY: &str = "dray.botMoves";

/// The old server lets go of a bot nobody says is still moving after 5 minutes.
const BEAT: Duration = Duration::from_secs(30);

/// What a composer holds and has not sent.
#[derive(Clone, Debug, Default)]
pub struct Unsent {
    pub text: String,
    pub files: Vec<Attachment>,
}

impl Unsent {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.files.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct Moves {
    /// The moves something is being done with, which waits its turn here.
    running: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    /// What was half written to a bot given up, by move, until its copy is listed.
    lifted: HashMap<String, Unsent>,
    /// This Mac's server has answered since launch.
    launched: bool,
}

#[derive(Deserialize)]
struct Exported {
    path: String,
}

impl Cloud {
    /// Moves `bot` from its server to `to`, and answers it there. The old one is
    /// deleted, or kept without its routines where a task or an answer is still
    /// coming back to it. A message half written to it goes along.
    pub fn move_bot(&self, bot: &Bot, from: &str, to: &str) -> Answer<Bot> {
        let (cloud, bot, from, to) = (self.clone(), bot.clone(), from.to_string(), to.to_string());
        async move {
            let open = cloud.noted().into_iter().filter(|m| m.bot == bot.id && m.from == from);
            for m in open {
                if let Some(made) = cloud.settle(&m).await? {
                    return Ok(made);
                }
            }
            // Both ends do work, so a sleeping cloud machine on either is woken first.
            try_join(cloud.wake_if_asleep(&from), cloud.wake_if_asleep(&to)).await?;
            let chat = cloud.chat_on(&from, &bot).await.ok().flatten();
            let m = Move {
                id: uuid::Uuid::new_v4().to_string(),
                bot: bot.id,
                from,
                to,
                chat,
            };
            // Noted with its turn held, or a connect could end it before its first step.
            let noted_and_run = async {
                cloud.note(&m, &bot.name).await?;
                cloud.run_move(&m, &bot.name).await
            };
            cloud.alone(&m, noted_and_run).await
        }
        .boxed()
    }

    /// Ends every move left open that `server`'s connecting may let end: all of
    /// them the first time This Mac's does, which is the app's launch.
    pub(crate) fn settle_moves(&self, server: &str) {
        let all = server == LOCAL && !std::mem::replace(&mut self.state().moves.launched, true);
        for m in self.noted() {
            if all || m.from == server || m.to == server {
                self.settle_soon(m);
            }
        }
    }

    /// The same for a server just listed. The launch may have come before the
    /// list, and a machine asleep, which never connects by itself, is woken only
    /// once it is known.
    pub(crate) fn settle_moves_with(&self, server: &str) {
        if self.state().moves.launched {
            let with = self.noted().into_iter().filter(|m| m.from == server || m.to == server);
            with.for_each(|m| self.settle_soon(m));
        }
    }

    fn settle_soon(&self, m: Move) {
        let cloud = self.clone();
        self.run(async move { drop(cloud.settle(&m).await) });
    }

    /// `bot`'s chat, read from `server` itself: this app's own list hears of a
    /// moved chat in its own time. The newest in its folder that is no routine's.
    pub fn bot_chat(&self, server: &str, bot: &Bot) -> Answer<Option<Value>> {
        let listed = self.invoke::<Vec<Value>>(server, "list_session_index_items", json!({ "archived": false }));
        let trim = |path: &str| path.trim_end_matches('/').to_string();
        let home = trim(&bot.path);
        async move {
            // Read loosely, so a newer server's row this build can't spell still counts.
            let chats = listed.await?.into_iter().filter(|i| {
                let at = i["cwd"].as_str().is_some_and(|cwd| trim(cwd) == home);
                at && i["archived"] != true && i["routineRun"].is_null()
            });
            let made = |i: &Value| DateTime::parse_from_rfc3339(i["created"].as_str()?).ok();
            Ok(chats.max_by_key(made))
        }
        .boxed()
    }

    async fn chat_on(&self, server: &str, bot: &Bot) -> Result<Option<String>, Error> {
        let chat = self.bot_chat(server, bot).await?;
        Ok(chat.and_then(|c| Some(c["sessionId"].as_str()?.to_string())))
    }

    fn noted(&self) -> Vec<Move> {
        self.saved(KEY).unwrap_or_default()
    }

    /// Keeps `m` in the file before its first step: a move that is only in memory
    /// is one a quit could leave with no bot on either server.
    async fn note(&self, m: &Move, name: &str) -> Result<(), Error> {
        let kept = self.edit_now(KEY, |noted: &mut Vec<Move>| noted.push(m.clone()));
        kept.await.map_err(|e| {
            self.forget(m);
            Error::new(format!("{name} was not moved: {e}"))
        })
    }

    fn forget(&self, m: &Move) {
        self.edit(KEY, |noted: &mut Vec<Move>| noted.retain(|n| n.id != m.id));
    }

    /// Runs `job` once whatever else this app is doing with `m` is over.
    async fn alone<T>(&self, m: &Move, job: impl Future<Output = T>) -> T {
        let turn = self.state().moves.running.entry(m.id.clone()).or_default().clone();
        let held = turn.lock().await;
        let done = job.await;
        drop(held);
        let running = &mut self.state().moves.running;
        // Only the map's and this one: nobody waits.
        if Arc::strong_count(&turn) == 2 {
            running.remove(&m.id);
        }
        done
    }

    async fn settle(&self, m: &Move) -> Result<Option<Bot>, Error> {
        self.alone(m, async {
            match self.noted().iter().any(|n| n.id == m.id) {
                true => self.end(m).await,
                false => Ok(None),
            }
        })
        .await
    }

    async fn run_move(&self, m: &Move, name: &str) -> Result<Bot, Error> {
        let (gone, failure) = {
            let steps = pin!(self.steps(m));
            let beat = pin!(async {
                loop {
                    self.sleep(BEAT).await;
                    self.tell(&m.from, "keep_bot_move", json!({ "moveId": m.id }));
                }
            });
            match select(steps, beat).await {
                Either::Left((ended, _)) => ended,
                Either::Right(((), _)) => unreachable!("the beat goes on"),
            }
        };
        // Asked even where a step failed: its answer may be all that was lost.
        match self.end(m).await {
            Ok(Some(made)) => Ok(made),
            Ok(None) => Err(failure.unwrap_or_else(|| Error::new(format!("{name} was not moved")))),
            Err(e) if gone => Err(Error::new(format!("{name} is still moving: {e}"))),
            Err(e) => Err(failure.unwrap_or(e)),
        }
    }

    /// The steps up to the old server giving the bot up. Whether it was asked
    /// to, and what went wrong.
    async fn steps(&self, m: &Move) -> (bool, Option<Error>) {
        let id = json!({ "moveId": m.id });
        let received = async {
            let begin = json!({ "id": m.bot, "moveId": m.id });
            let packed: Exported = self.invoke_newer(&m.from, "begin_bot_move", begin).await?;
            let carry = json!({ "from": m.from, "to": m.to, "path": packed.path });
            let path: String = self.invoke(LOCAL, "carry_bot", carry).await?;
            let receive = json!({ "moveId": m.id, "path": path });
            self.invoke_newer::<Value>(&m.to, "receive_bot_move", receive).await
        };
        if let Err(e) = received.await {
            return (false, Some(e));
        }
        let left = self.invoke::<Value>(&m.from, "leave_bot_move", id).await;
        (true, left.err())
    }

    /// Ends `m` the way its old server says it went: finished where that one gave
    /// the bot up, else undone. Answers the bot on its new server, `None` where it
    /// stays. Fails while the answer can't be had, or the finish can't be made.
    /// Both servers say `bots_changed` themselves, so their lists follow.
    async fn end(&self, m: &Move) -> Result<Option<Bot>, Error> {
        self.wake_if_asleep(&m.from).await?;
        if !self.drop_move(m, &m.from).await? {
            // The bot is back whether or not the copy can be thrown away yet.
            if self.drop_move(m, &m.to).await.is_ok() {
                self.forget(m);
            }
            return Ok(None);
        }
        self.lift_unsent(m).await;
        self.wake_if_asleep(&m.to).await?;
        let made: Bot = self.invoke(&m.to, "finish_bot_move", json!({ "moveId": m.id })).await?;
        // Still noted where its link dropped again, so the next connect carries it.
        if self.land_unsent(m, &made).await.is_ok() {
            self.forget(m);
        }
        Ok(Some(made))
    }

    /// Undoes `m` on `server`, unless the bot was already given up there, which
    /// it answers. A server from before moves could be undone holds nothing of it.
    async fn drop_move(&self, m: &Move, server: &str) -> Result<bool, Error> {
        let left = self.invoke::<Option<Value>>(server, "drop_bot_move", json!({ "moveId": m.id }));
        match left.await {
            Ok(left) => Ok(left.is_some()),
            Err(e) if is_unknown_command(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Takes what is half written to the old chat, once: a bot kept for its tasks
    /// can be written to again before the copy is listed, and that stays with it.
    async fn lift_unsent(&self, m: &Move) {
        let Some(chat) = &m.chat else { return };
        let held = self.state().moves.lifted.contains_key(&m.id);
        if !held {
            let unsent = self.host().take_unsent(chat).await;
            self.state().moves.lifted.insert(m.id.clone(), unsent);
        }
    }

    /// Puts it in the new chat, ahead of anything already written there.
    async fn land_unsent(&self, m: &Move, bot: &Bot) -> Result<(), Error> {
        let held = self.state().moves.lifted.get(&m.id).cloned();
        if let Some(unsent) = held.filter(|u| !u.is_empty())
            && let Some(there) = self.chat_on(&m.to, bot).await?
        {
            self.host().put_unsent(&there, unsent);
        }
        self.state().moves.lifted.remove(&m.id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::testing::{Fake, server, settle};

    /// One server's end of a move, as `bots/transfer.rs` keeps it.
    #[derive(Default)]
    struct Side {
        bots: Vec<&'static str>,
        moving: Option<String>,
        left: Vec<String>,
        arriving: Vec<String>,
        down: bool,
    }

    #[derive(Default)]
    struct Sides {
        a: Side,
        b: Side,
        /// Commands whose answer is lost after the server did them, once each.
        lost: Vec<&'static str>,
        /// The new server's link drops the moment the old one lets the bot go.
        cut: bool,
    }

    const STEPS: [&str; 7] = [
        "begin_bot_move",
        "receive_bot_move",
        "leave_bot_move",
        "drop_bot_move",
        "finish_bot_move",
        "list_session_index_items",
        "keep_bot_move",
    ];

    fn bot(id: &str, path: &str) -> Value {
        json!({ "id": id, "name": "Dev", "path": path, "created": "2026-01-01T00:00:00Z" })
    }

    impl Sides {
        fn run(&mut self, id: &str, cmd: &str, args: &Value) -> Result<Value, String> {
            let cut = self.cut;
            let side = if id == "a" { &mut self.a } else { &mut self.b };
            if side.down {
                return Err(format!("{id} is not connected"));
            }
            let m = args["moveId"].as_str().unwrap_or_default().to_string();
            let mut cuts = false;
            let answer = match cmd {
                "begin_bot_move" => {
                    side.moving = Some(m);
                    json!({ "path": "/pack", "bytes": 1 })
                }
                "receive_bot_move" => {
                    side.arriving.push(m);
                    Value::Null
                }
                "leave_bot_move" => {
                    if side.moving.as_ref() != Some(&m) {
                        return Err("The move was cut off. Move it again.".into());
                    }
                    side.moving = None;
                    side.left.push(m);
                    side.bots.clear();
                    cuts = cut;
                    json!({ "kept": false, "tasks": 0 })
                }
                "drop_bot_move" if side.left.contains(&m) => json!({ "kept": false, "tasks": 0 }),
                "drop_bot_move" => {
                    side.moving = None;
                    side.arriving.retain(|a| *a != m);
                    Value::Null
                }
                "finish_bot_move" => {
                    side.bots = vec!["dev"];
                    bot("new", "/new/dev")
                }
                "list_session_index_items" => {
                    let (id, cwd) = if id == "a" {
                        ("old", "/old/dev")
                    } else {
                        ("there", "/new/dev/")
                    };
                    let row = |id: &str, at: &str, more: Value| {
                        let mut row = json!({
                            "sessionId": id, "cwd": cwd, "projectPath": cwd, "title": "Dev", "harness": "claude_code",
                            "created": at, "modified": at, "status": "idle", "model": "opus", "archived": false,
                        });
                        row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                        row
                    };
                    let run = json!({ "routineRun": "r" });
                    match side.bots.is_empty() {
                        true => json!([]),
                        false => json!([
                            row("older", "2025-12-01T00:00:00Z", json!({})),
                            row(id, "2026-01-01T00:00:00Z", json!({})),
                            row("a-run", "2026-01-02T00:00:00Z", run),
                        ]),
                    }
                }
                _ => Value::Null,
            };
            self.b.down |= cuts;
            if let Some(at) = self.lost.iter().position(|c| *c == cmd) {
                self.lost.remove(at);
                return Err("the connection closed before the server answered".into());
            }
            Ok(answer)
        }
    }

    type World = Arc<Mutex<Sides>>;

    fn world() -> (Fake, World) {
        let world = World::default();
        world.lock().unwrap().a.bots = vec!["dev"];
        let fake = Fake::new();
        for cmd in STEPS {
            let world = world.clone();
            fake.on(cmd, move |server, args| world.lock().unwrap().run(server, cmd, args));
        }
        fake.on("carry_bot", |_, _| Ok(json!("/landed")));
        (fake, world)
    }

    fn go(cloud: &Cloud) -> Answer<Bot> {
        let dev = serde_json::from_value(bot("dev", "/old/dev")).unwrap();
        cloud.move_bot(&dev, "a", "b")
    }

    fn connects(cloud: &Cloud, server: &str) {
        cloud.event(server, "live_state", &json!({}));
    }

    /// The app quits and comes back: what it held in memory is gone.
    async fn relaunch(fake: &Fake) -> Cloud {
        let cloud = fake.cloud();
        connects(&cloud, LOCAL);
        settle().await;
        cloud
    }

    fn open(fake: &Fake) -> usize {
        fake.saved(KEY).map_or(0, |v| v.as_array().unwrap().len())
    }

    fn living(world: &World) -> Vec<&'static str> {
        let w = world.lock().unwrap();
        let sides = [("a", &w.a), ("b", &w.b)].into_iter();
        sides.filter(|(_, s)| !s.bots.is_empty()).map(|(id, _)| id).collect()
    }

    #[tokio::test]
    async fn it_lands_with_what_was_half_written_to_it() {
        let (fake, world) = world();
        fake.write("old", "half a sent");
        assert_eq!(go(&fake.cloud()).await.unwrap().id, "new");
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
        assert_eq!(
            (fake.written("old"), fake.written("there")),
            ("".into(), "half a sent".into())
        );
        let m = fake.calls("begin_bot_move")[0].1["moveId"].clone();
        assert_eq!(
            fake.calls("begin_bot_move"),
            [("a".into(), json!({ "id": "dev", "moveId": m }))]
        );
        assert_eq!(
            fake.calls("carry_bot"),
            [(LOCAL.into(), json!({ "from": "a", "to": "b", "path": "/pack" }))]
        );
        assert_eq!(
            fake.calls("receive_bot_move"),
            [("b".into(), json!({ "moveId": m, "path": "/landed" }))]
        );
        assert_eq!(fake.calls("leave_bot_move"), [("a".into(), json!({ "moveId": m }))]);
        assert_eq!(fake.calls("finish_bot_move"), [("b".into(), json!({ "moveId": m }))]);
    }

    #[tokio::test]
    async fn it_is_put_back_where_a_step_is_refused() {
        let (fake, world) = world();
        fake.write("old", "half a sent");
        world.lock().unwrap().lost.push("receive_bot_move");
        assert!(go(&fake.cloud()).await.unwrap_err().text.contains("closed"));
        assert_eq!((living(&world), open(&fake)), (vec!["a"], 0));
        assert_eq!(fake.written("old"), "half a sent");
        let w = world.lock().unwrap();
        assert!(w.a.moving.is_none() && w.b.arriving.is_empty());
    }

    #[tokio::test]
    async fn it_finishes_where_only_the_answer_of_letting_go_was_lost() {
        let (fake, world) = world();
        world.lock().unwrap().lost.push("leave_bot_move");
        assert_eq!(go(&fake.cloud()).await.unwrap().id, "new");
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
    }

    #[tokio::test]
    async fn one_the_app_quit_in_is_undone() {
        for step in ["begin_bot_move", "carry_bot", "receive_bot_move"] {
            let (fake, world) = world();
            fake.hold(step);
            tokio::spawn(go(&fake.cloud()));
            settle().await;
            assert_eq!((open(&fake), fake.calls(step).len()), (1, 1), "{step}");
            relaunch(&fake).await;
            assert_eq!((living(&world), open(&fake)), (vec!["a"], 0), "{step}");
            let w = world.lock().unwrap();
            assert!(w.a.moving.is_none() && w.b.arriving.is_empty(), "{step}");
        }
    }

    #[tokio::test]
    async fn one_the_app_quit_in_once_the_old_server_let_it_go_is_finished() {
        let (fake, world) = world();
        fake.hold("finish_bot_move");
        tokio::spawn(go(&fake.cloud()));
        settle().await;
        assert_eq!(fake.calls("finish_bot_move").len(), 1);
        assert!(living(&world).is_empty());
        fake.release("finish_bot_move");
        relaunch(&fake).await;
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
    }

    #[tokio::test]
    async fn it_finishes_once_the_new_server_is_back_and_says_so_meanwhile() {
        let (fake, world) = world();
        let cloud = relaunch(&fake).await;
        fake.write("old", "half a sent");
        world.lock().unwrap().cut = true;
        let why = go(&cloud).await.unwrap_err();
        assert_eq!(why.text, "Dev is still moving: b is not connected");
        assert_eq!((living(&world), open(&fake)), (vec![], 1));
        // Written to the old bot since, kept for its tasks: that one's to read.
        fake.write("old", "for the local one");
        world.lock().unwrap().b.down = false;
        // Another server's connecting ends nothing of this one.
        connects(&cloud, "c");
        settle().await;
        assert_eq!(open(&fake), 1);
        connects(&cloud, "b");
        settle().await;
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
        assert_eq!(fake.written("old"), "for the local one");
        assert_eq!(fake.written("there"), "half a sent");
    }

    #[tokio::test]
    async fn one_left_open_wakes_a_machine_listed_after_the_launch() {
        let (fake, world) = world();
        world.lock().unwrap().cut = true;
        go(&fake.cloud()).await.unwrap_err();
        let cloud = relaunch(&fake).await;
        assert_eq!((living(&world), open(&fake)), (vec![], 1));
        let woken = world.clone();
        fake.on("resume_boat", move |_, _| {
            woken.lock().unwrap().b.down = false;
            Ok(Value::Null)
        });
        let asleep = json!({ "cloud": true, "boat": { "phase": "stopped" } });
        cloud.set_servers(vec![server("b", asleep.clone())]);
        settle().await;
        cloud.set_servers(vec![server("b", json!({ "cloud": true, "status": "connected" }))]);
        settle().await;
        assert_eq!(fake.calls("resume_boat").len(), 1);
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
    }

    #[tokio::test]
    async fn moving_it_again_ends_the_one_left_open() {
        let (fake, world) = world();
        let cloud = fake.cloud();
        world.lock().unwrap().cut = true;
        go(&cloud).await.unwrap_err();
        world.lock().unwrap().b.down = false;
        assert_eq!(go(&cloud).await.unwrap().id, "new");
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
        assert_eq!(fake.calls("begin_bot_move").len(), 1, "no second copy");
    }

    #[tokio::test]
    async fn a_connect_in_the_middle_waits_its_turn() {
        let (fake, world) = world();
        let cloud = relaunch(&fake).await;
        fake.hold("carry_bot");
        let moving = tokio::spawn(go(&cloud));
        settle().await;
        connects(&cloud, "a");
        settle().await;
        assert!(fake.calls("drop_bot_move").is_empty());
        fake.answer("carry_bot", Ok(json!("/landed")));
        assert_eq!(moving.await.unwrap().unwrap().id, "new");
        settle().await;
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
        assert!(cloud.state().moves.running.is_empty());
    }

    #[tokio::test]
    async fn no_step_is_taken_before_the_move_is_in_the_file() {
        let (fake, world) = world();
        fake.hold("save");
        let moving = tokio::spawn(go(&fake.cloud()));
        settle().await;
        assert_eq!((fake.calls("begin_bot_move").len(), open(&fake)), (0, 0));
        fake.answer("save", Ok(Value::Null));
        assert_eq!(moving.await.unwrap().unwrap().id, "new");
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
    }

    #[tokio::test]
    async fn one_that_cant_be_noted_is_refused() {
        let (fake, world) = world();
        let cloud = fake.cloud();
        fake.on("save", |_, _| Err("No space left on device".into()));
        let why = go(&cloud).await.unwrap_err().text;
        assert_eq!(why, "Dev was not moved: No space left on device");
        assert!(fake.calls("begin_bot_move").is_empty() && cloud.noted().is_empty());
        assert_eq!((living(&world), open(&fake)), (vec!["a"], 0));
        fake.on("save", |_, _| Ok(Value::Null));
        assert_eq!(go(&cloud).await.unwrap().id, "new");
    }

    #[tokio::test]
    async fn a_connect_as_it_is_noted_waits_its_turn() {
        let (fake, world) = world();
        let cloud = relaunch(&fake).await;
        fake.hold("save");
        let moving = tokio::spawn(go(&cloud));
        settle().await;
        assert_eq!(cloud.noted().len(), 1);
        connects(&cloud, "a");
        settle().await;
        assert!(fake.calls("drop_bot_move").is_empty());
        fake.answer("save", Ok(Value::Null));
        assert_eq!(moving.await.unwrap().unwrap().id, "new");
        settle().await;
        assert_eq!((living(&world), open(&fake)), (vec!["b"], 0));
        assert_eq!(fake.calls("begin_bot_move").len(), 1);
        assert!(cloud.state().moves.running.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn the_old_server_is_told_it_goes_on_until_it_ends() {
        let (fake, _) = world();
        fake.hold("carry_bot");
        let moving = tokio::spawn(go(&fake.cloud()));
        tokio::time::sleep(BEAT * 2 + BEAT / 2).await;
        assert_eq!(fake.calls("keep_bot_move").len(), 2);
        assert_eq!(fake.calls("keep_bot_move")[0].0, "a");
        fake.answer("carry_bot", Ok(json!("/landed")));
        moving.await.unwrap().unwrap();
        tokio::time::sleep(BEAT * 3).await;
        assert_eq!(fake.calls("keep_bot_move").len(), 2);
    }

    #[tokio::test]
    async fn a_server_from_before_these_steps_says_it_needs_an_update() {
        let (fake, world) = world();
        for cmd in ["begin_bot_move", "drop_bot_move"] {
            fake.on(cmd, move |_, _| Err(format!("unknown command {cmd}")));
        }
        assert_eq!(go(&fake.cloud()).await.unwrap_err().too_old.as_deref(), Some("a"));
        assert_eq!((living(&world), open(&fake)), (vec!["a"], 0));
    }

    #[tokio::test]
    async fn a_machine_asleep_is_woken_first() {
        let (fake, _) = world();
        let cloud = fake.cloud();
        cloud.set_servers(vec![server(
            "b",
            json!({ "cloud": true, "boat": { "phase": "stopped" } }),
        )]);
        fake.on("resume_boat", |_, _| Err("no hours left".into()));
        assert_eq!(go(&cloud).await.unwrap_err().text, "no hours left");
        assert_eq!(fake.calls("resume_boat"), [(LOCAL.into(), json!({ "id": "b" }))]);
        assert!(fake.calls("begin_bot_move").is_empty());
        assert_eq!(open(&fake), 0);
    }
}
