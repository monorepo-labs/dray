use ui_base::store::LOCAL;

use super::*;

/// A core with its tabs, and a reader for what it asked.
#[derive(Default)]
struct Rig {
    core: Core,
    tabs: Terminals,
}

impl Rig {
    fn new_tab(&self, row: &str, server: &str, home: bool, session: Option<&str>) -> TermTab {
        self.tabs.next(row, server, home, session, true)
    }

    fn open(&mut self, row: &str, tab: &TermTab) {
        self.core.open(&mut self.tabs, row, tab.clone(), true);
    }

    fn close(&mut self, row: &str, tab: &TermTab) {
        self.core.close(&mut self.tabs, row, &tab.key);
    }

    /// Everything asked since the last look.
    fn asked(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.core.out)
    }

    /// Only the calls, as `cmd` and one argument worth reading.
    fn calls(&mut self) -> Vec<String> {
        said(&self.asked())
    }

    /// Closes sent, each with where to and what its answer is for.
    fn closes(&mut self) -> Vec<(String, String, Then)> {
        let close = |o| match o {
            Out::Call {
                server,
                cmd: "terminal_close",
                args,
                then,
            } => Some((server, args["sessionId"].as_str().unwrap().to_string(), then)),
            _ => None,
        };
        self.asked().into_iter().filter_map(close).collect()
    }

    fn answer(&mut self, close: (String, String, Then), ok: bool) {
        let Then::Closed { key, token, row, tab } = close.2 else {
            panic!("not a close")
        };
        self.core.closed(&key, token, row, tab, ok);
    }

    fn event(&mut self, name: &str, payload: Value) {
        self.core.event(&mut self.tabs, LOCAL, name, &payload);
    }

    fn output(&mut self, start: u64, data: &str) {
        let end = start + data.len() as u64;
        self.event(
            "terminal_output",
            json!({ "terminal": "s", "start": start, "end": end, "data": data }),
        );
    }

    /// Fires every timer asked for that `pick` wants.
    fn fire(&mut self, timers: &[Out], pick: fn(&Timer) -> bool) {
        for out in timers {
            if let Out::After(_, timer) = out
                && pick(timer)
            {
                self.core.fired(&self.tabs, timer.clone());
            }
        }
    }
}

fn said(outs: &[Out]) -> Vec<String> {
    let call = |o: &Out| match o {
        Out::Call { cmd, args, .. } => {
            let more = ["data", "end", "rows"]
                .iter()
                .find_map(|k| args.get(*k).map(|v| format!(" {v}")));
            Some(format!("{cmd}{}", more.unwrap_or_default()))
        }
        _ => None,
    };
    outs.iter().filter_map(call).collect()
}

/// What the emulator was fed.
fn fed(outs: &[Out]) -> String {
    let data = |o: &Out| match o {
        Out::Write { data, .. } => Some(data.clone()),
        _ => None,
    };
    outs.iter().filter_map(data).collect()
}

fn attempt(outs: &[Out]) -> u64 {
    let open = |o: &Out| match o {
        Out::Call {
            then: Then::Opened(_, n),
            ..
        } => Some(*n),
        _ => None,
    };
    outs.iter().rev().find_map(open).expect("no open went out")
}

/// Session `s`'s own terminal on screen, its open out.
fn shown() -> (Rig, Id, u64) {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s", LOCAL, false, None);
    rig.open("s", &tab);
    let id = rig.core.show("s", &Shell::of("s", &tab));
    rig.core.sized(&id, 40, 120);
    let asked = rig.asked();
    let n = attempt(&asked);
    (rig, id, n)
}

/// The same, its screen drawn up to `end`.
fn joined(end: u64) -> (Rig, Id) {
    let (mut rig, id, n) = shown();
    rig.core
        .opened(&id, n, Ok(json!({ "data": "$ ", "end": end, "exited": null })));
    rig.core.parsed(&id, end);
    rig.asked();
    (rig, id)
}

fn vps_home() -> TermTab {
    Terminals::default().next("s", "vps", true, None, true)
}

// "closing a shell on another machine" in terminal.test.ts.

#[test]
fn a_close_refused_while_the_machine_was_away_is_sent_again_once_it_is_back() {
    let mut rig = Rig::default();
    rig.open("s1", &vps_home());
    rig.core.close_elsewhere(&mut rig.tabs, "s1", LOCAL);
    let mut closes = rig.closes();
    assert_eq!(closes.len(), 1);
    rig.answer(closes.remove(0), false);
    rig.core.connected("vps");
    let mut closes = rig.closes();
    assert_eq!(closes.len(), 1);
    rig.answer(closes.remove(0), true);
    rig.core.connected("vps");
    assert_eq!(rig.closes(), []);
}

#[test]
fn a_close_is_never_sent_again_for_a_tab_reopened_while_it_was_out() {
    let mut rig = Rig::default();
    rig.open("s2", &vps_home());
    rig.close("s2", &vps_home());
    let mut closes = rig.closes();
    rig.open("s2", &vps_home());
    rig.answer(closes.remove(0), false);
    rig.core.connected("vps");
    assert_eq!(rig.closes(), []);
}

#[test]
fn a_queued_close_is_dropped_once_the_tab_is_reopened() {
    let mut rig = Rig::default();
    rig.open("s3", &vps_home());
    rig.close("s3", &vps_home());
    let mut closes = rig.closes();
    rig.answer(closes.remove(0), false);
    rig.open("s3", &vps_home());
    rig.core.connected("vps");
    assert_eq!(rig.closes(), []);
}

#[test]
fn the_sessions_own_machine_is_left_to_its_own_server() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s4", LOCAL, true, None);
    rig.open("s4", &tab);
    rig.core.close_elsewhere(&mut rig.tabs, "s4", LOCAL);
    assert_eq!(rig.closes(), []);
}

#[test]
fn every_terminal_the_session_has_on_another_machine_ends() {
    let mut rig = Rig::default();
    for _ in 0..2 {
        let tab = rig.new_tab("s5", "vps", true, None);
        rig.open("s5", &tab);
    }
    rig.core.close_elsewhere(&mut rig.tabs, "s5", LOCAL);
    let servers: Vec<_> = rig.closes().into_iter().map(|c| c.0).collect();
    assert_eq!(servers, ["vps", "vps"]);
}

// "a bot's task lit in its row", the cases that close one.

#[test]
fn closing_a_tasks_tab_ends_the_tasks_shell_not_the_bots() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("bot3", "far", false, Some("task3"));
    rig.open("bot3", &tab);
    rig.close("bot3", &tab);
    let closes = rig.closes();
    assert_eq!(closes.len(), 1);
    assert_eq!((&*closes[0].0, &*closes[0].1), ("far", "task3"));
}

#[test]
fn a_tasks_shell_runs_on_when_the_bots_chat_settles() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("bot4", "far", false, Some("task4"));
    rig.open("bot4", &tab);
    rig.core.close_elsewhere(&mut rig.tabs, "bot4", LOCAL);
    assert_eq!(rig.closes(), []);
    assert_eq!(rig.new_tab("bot4", "far", false, Some("task4")).n, 1);
}

#[test]
fn a_tasks_tab_leaves_the_bots_row_when_the_task_settles() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("bot5", "far", false, Some("task5"));
    rig.open("bot5", &tab);
    rig.core.close_elsewhere(&mut rig.tabs, "task5", LOCAL);
    assert_eq!(rig.new_tab("bot5", "far", false, Some("task5")).n, 1);
}

#[test]
fn closing_a_tab_frees_its_number() {
    let mut rig = Rig::default();
    let first = rig.new_tab("n1", LOCAL, false, None);
    rig.open("n1", &first);
    let second = rig.new_tab("n1", LOCAL, false, None);
    rig.open("n1", &second);
    rig.close("n1", &first);
    assert_eq!(rig.new_tab("n1", LOCAL, false, None).n, 1);
}

// Not covered in React, whose tests stub the emulator out.

#[test]
fn a_shell_opens_once_at_the_size_of_its_box() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s", LOCAL, false, None);
    rig.open("s", &tab);
    let id = rig.core.show("s", &Shell::of("s", &tab));
    let shown = rig.asked();
    assert_eq!(said(&shown), [""; 0]);
    assert_eq!(shown, [Out::Wake("local|s".into()), Out::Focus("local|s".into())]);
    rig.core.sized(&id, 40, 120);
    assert_eq!(rig.calls(), ["terminal_open 40"]);
    rig.core.sized(&id, 40, 120);
    assert_eq!(rig.calls(), [""; 0]);
}

#[test]
fn output_before_the_snapshots_end_is_a_repeat() {
    let (mut rig, id, n) = shown();
    rig.output(0, "old");
    rig.output(10, "new");
    assert_eq!(fed(&rig.asked()), "", "held while the open is out");
    rig.core
        .opened(&id, n, Ok(json!({ "data": "screen ", "end": 10, "exited": null })));
    let outs = rig.asked();
    assert_eq!(outs[0], Out::Reset("local|s".into()));
    assert_eq!(fed(&outs), "screen new");
    rig.output(10, "new");
    rig.output(13, "er");
    assert_eq!(fed(&rig.asked()), "er");
}

#[test]
fn a_hole_in_the_output_fetches_the_screen_again() {
    let (mut rig, id) = joined(10);
    rig.output(20, "later");
    let outs = rig.asked();
    assert_eq!((fed(&outs), said(&outs)), ("".into(), vec!["terminal_open 40".into()]));
    // A second hole while that is out waits for it, then fetches once more.
    rig.event("terminal_gap", json!({ "terminals": ["s", "other"] }));
    rig.event("terminal_gap", json!({ "terminals": ["s"] }));
    assert_eq!(rig.calls(), [""; 0]);
    let reply = json!({ "data": "", "end": 25, "exited": null });
    rig.core.opened(&id, attempt(&outs), Ok(reply.clone()));
    let outs = rig.asked();
    assert_eq!(said(&outs), ["terminal_open 40"]);
    rig.core.opened(&id, attempt(&outs), Ok(reply));
    assert_eq!(rig.calls(), [""; 0]);
}

#[test]
fn a_hole_among_held_output_fetches_again_after_the_open() {
    let (mut rig, id, n) = shown();
    rig.output(30, "x");
    rig.core
        .opened(&id, n, Ok(json!({ "data": "", "end": 10, "exited": null })));
    assert_eq!(rig.calls(), ["terminal_open 40"]);
}

#[test]
fn parsed_output_is_acknowledged_by_the_window_or_on_catching_up() {
    let (mut rig, id) = joined(10);
    let big = "x".repeat(100 * 1024);
    let mut at = 10;
    for _ in 0..3 {
        rig.output(at, &big);
        at += big.len() as u64;
    }
    rig.asked();
    let step = big.len() as u64;
    rig.core.parsed(&id, 10 + step);
    assert_eq!(rig.calls(), [""; 0], "under the window, and more to parse");
    rig.core.parsed(&id, 10 + 2 * step);
    assert_eq!(rig.calls(), [format!("terminal_ack {}", 10 + 2 * step)]);
    rig.core.parsed(&id, at);
    assert_eq!(rig.calls(), [format!("terminal_ack {at}")], "caught up");
    rig.core.parsed(&id, at);
    assert_eq!(rig.calls(), [""; 0]);
}

#[test]
fn keys_go_one_write_at_a_time_in_order() {
    let (mut rig, id) = joined(10);
    rig.core.sent(&id, "l");
    assert_eq!(rig.calls(), [r#"terminal_write "l""#]);
    rig.core.sent(&id, "s");
    rig.core.sent(&id, "\r");
    assert_eq!(rig.calls(), [""; 0]);
    rig.core.written(&id);
    assert_eq!(rig.calls(), [r#"terminal_write "s\r""#]);
    rig.core.written(&id);
    assert_eq!(rig.calls(), [""; 0]);
}

#[test]
fn keys_wait_for_the_open_they_were_typed_during() {
    let (mut rig, id, n) = shown();
    rig.core.sent(&id, "ls");
    assert_eq!(rig.calls(), [""; 0]);
    // A gap meanwhile opens it again; the keys do not wait on that one too.
    rig.event("terminal_gap", json!({ "terminals": ["s"] }));
    rig.core
        .opened(&id, n, Ok(json!({ "data": "$ ", "end": 2, "exited": null })));
    assert_eq!(rig.calls(), ["terminal_open 40", r#"terminal_write "ls""#]);
}

#[test]
fn keys_wait_for_a_fresh_shells_prompt() {
    let is_prompt = |t: &Timer| matches!(t, Timer::Prompt(..));
    for first_output in [true, false] {
        let (mut rig, id, n) = shown();
        rig.core.sent(&id, "ls");
        rig.core
            .opened(&id, n, Ok(json!({ "data": "", "end": 0, "exited": null })));
        let never = rig.asked();
        assert_eq!(said(&never), [""; 0]);
        assert!(never.iter().any(|o| matches!(o, Out::After(1500, Timer::Prompt(..)))));
        if first_output {
            rig.output(0, "$ ");
            rig.output(2, "\x1b[K");
            let lands = rig.asked();
            let timers = lands.iter().filter(|o| matches!(o, Out::After(150, _)));
            assert_eq!(timers.count(), 1);
            rig.fire(&lands, is_prompt);
        } else {
            rig.fire(&never, is_prompt);
        }
        assert_eq!(rig.calls(), [r#"terminal_write "ls""#]);
        // Once only: the next key goes straight out.
        rig.fire(&never, is_prompt);
        rig.core.written(&id);
        rig.core.sent(&id, "x");
        assert_eq!(rig.calls(), [r#"terminal_write "x""#]);
    }
}

#[test]
fn a_key_after_the_shell_exits_starts_a_fresh_one_once() {
    let (mut rig, id) = joined(10);
    rig.event("terminal_exit", json!({ "terminal": "s", "code": 130 }));
    assert_eq!(fed(&rig.asked()), "\r\n\x1b[2m[exited 130]\x1b[0m\r\n");
    rig.core.sent(&id, "a");
    rig.core.sent(&id, "b");
    let outs = rig.asked();
    assert_eq!(said(&outs), ["terminal_open 40"]);
    rig.core.opened(
        &id,
        attempt(&outs),
        Ok(json!({ "data": "$ ", "end": 2, "exited": null })),
    );
    rig.core.sent(&id, "c");
    assert_eq!(rig.calls(), [r#"terminal_write "c""#]);
}

#[test]
fn a_refused_open_says_why() {
    let (mut rig, id, n) = shown();
    rig.core.opened(&id, n, Err("no session".into()));
    assert_eq!(fed(&rig.asked()), "\r\n\x1b[2mno session\x1b[0m\r\n");
}

#[test]
fn a_reconnect_opens_every_terminal_again() {
    let (mut rig, _) = joined(10);
    rig.core.connected("vps");
    assert_eq!(rig.calls(), [""; 0]);
    rig.core.connected(LOCAL);
    assert_eq!(rig.calls(), ["terminal_open 40"]);
}

#[test]
fn a_terminal_off_screen_sleeps_unless_it_comes_back() {
    let is_sleep = |t: &Timer| matches!(t, Timer::Sleep(..));
    let (mut rig, id) = joined(10);
    let shell = Shell {
        server: LOCAL.into(),
        session: "s".into(),
        home: false,
        n: 1,
    };
    rig.core.rest(&id);
    let rested = rig.asked();
    assert!(matches!(rested[..], [Out::After(20_000, _)]));
    assert_eq!(rig.core.show("s", &shell), id, "the same emulator");
    rig.asked();
    rig.fire(&rested, is_sleep);
    assert_eq!(rig.asked(), []);

    rig.core.rest(&id);
    let rested = rig.asked();
    rig.fire(&rested, is_sleep);
    let slept = rig.asked();
    assert_eq!(slept[0], Out::Dispose("local|s".into()));
    assert_eq!(said(&slept), ["terminal_unwatch"]);
    rig.output(10, "unheard");
    assert_eq!(rig.asked(), []);

    // Shown again it is a new one, and what was meant for the old lands nowhere.
    let woken = rig.core.show("s", &shell);
    assert_ne!(woken, id);
    assert!(rig.asked().contains(&Out::Wake("local|s".into())));
    rig.core.sent(&id, "stale");
    assert_eq!(rig.asked(), []);
    rig.core.sized(&woken, 40, 120);
    assert_eq!(rig.calls(), ["terminal_open 40"]);
}

#[test]
fn a_terminal_never_sleeps_while_its_open_is_out() {
    let (mut rig, id, _) = shown();
    rig.core.rest(&id);
    let rested = rig.asked();
    rig.fire(&rested, |t| matches!(t, Timer::Sleep(..)));
    assert!(matches!(rig.asked()[..], [Out::After(20_000, Timer::Sleep(..))]));
}

#[test]
fn only_the_last_of_a_run_of_resizes_is_sent() {
    let (mut rig, id) = joined(10);
    for rows in [30, 31, 32] {
        rig.core.sized(&id, rows, 100);
    }
    let timers = rig.asked();
    rig.fire(&timers, |t| matches!(t, Timer::Resize(..)));
    assert_eq!(rig.calls(), ["terminal_resize 32"]);
}

#[test]
fn keys_typed_before_the_pane_has_focus_reach_the_terminal_in_order() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s", LOCAL, false, None);
    rig.core.open(&mut rig.tabs, "s", tab.clone(), false);
    assert!(rig.core.claimed(Some("l"), false));
    assert!(!rig.core.claimed(None, false), "a chord is nobody's to hold");
    let id = rig.core.show("s", &Shell::of("s", &tab));
    assert!(rig.core.claimed(Some("s"), false));
    // The box is not measured yet, so there is no shell to write to.
    assert_eq!(rig.calls(), [""; 0]);
    rig.core.sized(&id, 40, 120);
    let opened = rig.asked();
    assert_eq!(said(&opened), ["terminal_open 40"]);
    rig.core.opened(
        &id,
        attempt(&opened),
        Ok(json!({ "data": "$ ", "end": 2, "exited": null })),
    );
    assert_eq!(rig.calls(), [r#"terminal_write "ls""#]);
    // The first key that reaches the terminal itself ends it.
    assert!(!rig.core.claimed(Some("x"), true));
    assert!(!rig.core.claiming());
}

#[test]
fn held_keys_are_sent_once_the_terminal_is_up() {
    let (mut rig, id) = joined(10);
    rig.core.light(&mut rig.tabs, "s", "terminal");
    let timers = rig.asked();
    rig.core.claimed(Some("l"), false);
    rig.core.claimed(Some("s"), false);
    assert_eq!(rig.asked(), []);
    // Already on screen, so nothing mounts to take them; the timer does.
    rig.fire(&timers, |t| matches!(t, Timer::Claim(_)));
    let outs = rig.asked();
    assert_eq!(said(&outs), [r#"terminal_write "ls""#]);
    assert!(outs.contains(&Out::Focus(id.key.clone())));
}

#[test]
fn a_claim_ends_on_a_click_once_its_terminal_is_known_or_after_a_while() {
    let (mut rig, _) = joined(10);
    rig.core.light(&mut rig.tabs, "s", "terminal");
    rig.core.clicked();
    assert!(rig.core.claiming(), "the click that picked the tab");
    let timers = rig.asked();
    rig.fire(&timers, |t| matches!(t, Timer::Claim(_)));
    rig.core.clicked();
    assert!(!rig.core.claiming());

    rig.core.light(&mut rig.tabs, "s", "terminal");
    rig.core.now += 1501;
    assert!(!rig.core.claimed(Some("x"), false));
    assert!(!rig.core.claiming());
}

#[test]
fn a_claim_with_no_terminal_to_go_to_is_let_go() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s", LOCAL, false, None);
    rig.core.open(&mut rig.tabs, "s", tab, false);
    let timers = rig.asked();
    rig.fire(&timers, |t| matches!(t, Timer::Claim(_)));
    assert!(!rig.core.claiming());
}

#[test]
fn a_terminal_an_agent_opens_goes_up_unlit() {
    let mut rig = Rig::default();
    let started = json!({ "terminal": "s#2", "sessionId": "s", "home": false, "n": 2 });
    rig.event("terminal_started", started.clone());
    rig.event("terminal_started", started);
    let keys: Vec<_> = rig.tabs.tabs("s").iter().map(|t| t.key.as_str()).collect();
    assert_eq!((keys, rig.tabs.lit("s")), (vec!["terminal#2"], None));
}

#[test]
fn a_terminal_an_agent_opens_is_not_doubled_beside_its_tab_in_a_bots_row() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("bot", LOCAL, false, Some("task"));
    rig.open("bot", &tab);
    rig.event(
        "terminal_started",
        json!({ "terminal": "task", "sessionId": "task", "home": false, "n": 1 }),
    );
    assert_eq!(rig.tabs.tabs("task"), []);
    rig.event(
        "terminal_closed",
        json!({ "terminal": "task", "sessionId": "task", "home": false, "n": 1 }),
    );
    assert_eq!(rig.tabs.tabs("bot"), []);
}

#[test]
fn a_terminal_closed_elsewhere_goes_with_its_emulator() {
    let (mut rig, _) = joined(10);
    rig.event(
        "terminal_closed",
        json!({ "terminal": "s", "sessionId": "s", "home": false, "n": 1 }),
    );
    assert_eq!(rig.tabs.tabs("s"), []);
    assert_eq!(rig.asked(), [Out::Dispose("local|s".into())]);
}

#[test]
fn an_older_servers_event_names_its_terminal_by_id_alone() {
    let mut rig = Rig::default();
    let tab = rig.new_tab("s", LOCAL, true, None);
    rig.open("s", &tab);
    rig.event("terminal_closed", json!({ "terminal": "s:home" }));
    assert_eq!(rig.tabs.tabs("s"), []);
}
