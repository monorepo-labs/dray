//! Drives the store against the server in `DRAY_HOME`, and prints its state.
//!
//!   DRAY_HOME=~/.dray-rune cargo run -q -p ui-base --example store -- settle 5eed… drafts
//!
//! Each word is an action, with its session, project or text after it. With
//! none it prints the lists.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};
use ui_store::order::{Live, live_groups, settled_groups};
use ui_store::{Ask, Draft, Effect, Flags, Origin, Read, Store, time};
use ui_wire::{Event, Reply, Signal, Wire, error_text};

enum Heard {
    Signal(Signal),
    Read(Read, u64, Reply),
    Answer(Ask, Reply),
}

struct Driver {
    store: Store,
    wire: Wire,
    send: Sender<Heard>,
    hear: Receiver<Heard>,
}

impl Driver {
    fn read(&self, read: Read) {
        let (cmd, args) = match &read {
            Read::Sessions => ("list_session_index_items", json!({ "archived": false })),
            Read::Settled => ("list_session_index_items", json!({ "archived": true })),
            Read::Projects => ("list_projects", json!({})),
            Read::Bots => ("list_bots", json!({})),
            Read::Previews | Read::Agents | Read::Transcript(_) => return,
        };
        let (send, asked) = (self.send.clone(), self.store.asked());
        self.wire
            .call(cmd, args, move |reply| drop(send.send(Heard::Read(read, asked, reply))));
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Ask(ask) => {
                    println!("  → {} {}", ask.cmd, ask.args);
                    let send = self.send.clone();
                    self.wire.call(ask.cmd, ask.args.clone(), move |reply| {
                        drop(send.send(Heard::Answer(ask, reply)))
                    });
                }
                Effect::Read(read) => self.read(read),
                Effect::Later(wait, then) => {
                    std::thread::sleep(wait);
                    let next = then(&mut self.store);
                    self.run(next);
                }
                Effect::Open(id) => println!("  open {id}"),
                Effect::Leave(id) => println!("  leave {id}"),
                Effect::Fail(why) | Effect::FailHere(why) => println!("  failed: {why}"),
                Effect::CleanupFailed { title, reason, .. } => println!("  {title} kept its worktree: {reason}"),
                Effect::Keep(key, value) => println!("  keep {key} = {value}"),
                Effect::Anew => {}
                Effect::Hold(_) => {}
                Effect::Done(landed) | Effect::Release(_, landed) => println!("  landed: {landed}"),
            }
        }
    }

    /// Takes everything the server says until it goes quiet.
    fn settle(&mut self) {
        while let Ok(heard) = self.hear.recv_timeout(Duration::from_millis(700)) {
            match heard {
                Heard::Signal(Signal::Up) => self.store.connected(),
                Heard::Signal(Signal::Down(why)) => self.store.dropped(why),
                Heard::Signal(Signal::Event(Event { name, payload, .. })) => {
                    println!("  ← {name}");
                    for read in self.store.event(&name, &payload) {
                        self.read(read);
                    }
                    let asked = self.store.outbox();
                    self.run(asked);
                }
                Heard::Read(read, asked, Ok(list)) => match read {
                    Read::Sessions => self.store.land_rows("local", false, list, asked),
                    Read::Settled => self.store.land_rows("local", true, list, asked),
                    Read::Projects => {
                        let picked = self.store.land_projects(list);
                        self.run(picked);
                    }
                    _ => self.store.land_bots(list),
                },
                Heard::Read(read, _, Err(e)) => println!("  {read:?} failed: {}", error_text(&e)),
                Heard::Answer(ask, reply) => {
                    let next = ask.answer(&mut self.store, reply.map_err(|e| error_text(&e)));
                    self.run(next);
                }
            }
        }
    }

    fn print(&self) {
        let store = &self.store;
        let live = Live {
            status: &|i| store.status(i),
            asking: &|id| store.asking(id),
            mark: &|_| None,
            now: time::now_millis(),
        };
        let settled = store.listed_settled().unwrap_or_default();
        println!("sessions");
        for group in live_groups(&store.listed_sessions(), &live) {
            println!("  --");
            for row in group.rows() {
                let i = row.item;
                let indent = "  ".repeat(row.depth);
                println!("  {indent}{} [{:?}] {}", i.session_id, store.status(i), i.title);
            }
        }
        println!("settled");
        for group in settled_groups(&settled, &store.projects) {
            for row in group.rows() {
                println!("  {} {}", row.item.session_id, row.item.title);
            }
        }
        println!("projects, picked {:?}", store.project);
        for p in &store.projects {
            println!("  {} {:?}", p.path, p.space);
        }
        println!("bots");
        for entry in store.bot_entries() {
            let chat = store.bot_chat(entry.bot);
            let ids: Vec<&str> = chat.iter().map(|i| i.session_id.as_str()).collect();
            let crew = ids.split_last().map_or(0, |(last, earlier)| {
                store.heard(|heard| ui_store::crew::rows(&store.active(), last, earlier, heard).len())
            });
            println!("  {} with {crew} tasks", entry.bot.name);
        }
        println!("drafts");
        for draft in store.drafts.list() {
            println!("  {} {}", draft.id, draft.title());
        }
    }
}

fn main() {
    let (send, hear) = channel();
    let signals = send.clone();
    let wire = Wire::attach(move |signal| drop(signals.send(Heard::Signal(signal))));
    let mut store = Store::default();
    store.settled = Some(Vec::new());
    let mut on = Driver {
        store,
        wire,
        send,
        hear,
    };
    on.settle();
    let mut words = std::env::args().skip(1);
    while let Some(verb) = words.next() {
        let mut word = || words.next().unwrap_or_default();
        println!("{verb}");
        let store = &mut on.store;
        let effects = match verb.as_str() {
            "settle" => store.set_flags(&word(), Flags::settled(true)),
            "unsettle" => store.set_flags(&word(), Flags::settled(false)),
            "pin" => store.set_flags(&word(), Flags::pinned(true)),
            "aside" => store.set_flags(&word(), Flags::aside(true)),
            "unread" => store.mark_unread(&word()),
            "detach" => store.detach(&word()),
            "delete" => store.delete(&word()),
            "fork" => store.fork(&word(), false),
            "fork-worktree" => store.fork(&word(), true),
            "remove-worktree" => store.remove_worktree(&word(), Origin::Asked),
            "rename" => {
                let id = word();
                store.rename(&id, &word())
            }
            "attach" => {
                let id = word();
                match ui_store::bots::named(&store.bots, &word()).cloned() {
                    Some(bot) => store.attach(&id, &bot),
                    None => continue,
                }
            }
            "pick" => store.select_project(Some(&word())),
            "branch" => store.select_branch(&word()),
            "space" => {
                let path = word();
                store.set_project_space(&path, Some(&word()))
            }
            "retag" => {
                let from = word();
                store.retag_space(&from, Some(&word()))
            }
            "down" => store.move_project(&word(), 1),
            "draft" => {
                let id = word();
                let saved = json!({ "id": id, "prompt": word(), "projectPath": store.project, "created": "2026-01-01T00:00:00Z" });
                store.save_draft(serde_json::from_value::<Draft>(saved).expect("a draft"))
            }
            "type" => {
                let (id, prompt) = (word(), word());
                store.update_draft(&id, |d| d.prompt = prompt)
            }
            "undraft" => store.remove_draft(&word()),
            other => {
                println!("  no such action: {other}");
                continue;
            }
        };
        on.run(effects);
        on.settle();
    }
    on.print();
    if let Some(list) = &on.store.branches.list {
        println!(
            "branches {} pending {:?}",
            Value::from(list.branches.clone()),
            on.store.branches.pending
        );
    }
}
