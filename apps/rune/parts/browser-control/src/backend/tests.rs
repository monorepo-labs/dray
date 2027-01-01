use std::sync::mpsc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dray_proto::{BrowserAction, Locator};

use super::*;
use ui_base::pages::Done;

/// A browser that keeps tabs and writes down what it was asked.
#[derive(Default)]
struct Fake {
    tabs: Vec<Tab>,
    said: Vec<(i32, String)>,
    /// DevTools calls it was told not to answer.
    unanswered: Vec<Done>,
    hang: BTreeSet<i32>,
    /// Tabs whose document a whole-page picture has moved.
    moved: BTreeSet<i32>,
    /// How big a page says it is.
    size: HashMap<i32, String>,
    /// How big it was last asked to be.
    asked: HashMap<i32, String>,
    /// Tabs whose page asks before it goes, and whether the reader has kept it by then.
    guarded: HashMap<i32, bool>,
    /// Tabs whose page crashes as it loads, which is told of a moment after the load's end.
    dies: BTreeSet<i32>,
    /// What befalls a tab at its nth picture from here.
    trouble: HashMap<i32, (u32, Trouble)>,
    next: i32,
}

type Work = Box<dyn FnOnce(&mut Fake) + Send>;

#[derive(Clone, Copy)]
enum Trouble {
    /// The engine never answers it.
    Lost,
    Refused,
    /// It is answered, and then the tab has another document.
    Left,
}

/// What the verbs did, and a way onto the thread that does it.
struct World {
    jobs: mpsc::Sender<Work>,
    events: Arc<Mutex<Vec<(&'static str, Value)>>>,
}

/// One for the whole run, as the statics under test are. Every test has a
/// session of its own.
static WORLD: LazyLock<World> = LazyLock::new(|| {
    let home = std::env::temp_dir().join(format!("browser-control-{}", std::process::id()));
    // SAFETY: the first thing any test here does, before a thread of ours reads it.
    unsafe { std::env::set_var("DRAY_HOME", &home) };
    let (jobs, inbox) = mpsc::channel::<Work>();
    std::thread::spawn(move || {
        let mut fake = Fake::default();
        for job in inbox {
            job(&mut fake);
            refresh(&fake);
        }
    });
    let events: Arc<Mutex<Vec<_>>> = Arc::default();
    let raised = events.clone();
    let poster = Mutex::new(jobs.clone());
    connect(Ui {
        post: Box::new(move |job| {
            let _ = held(&poster).send(Box::new(move |fake| {
                job(fake);
            }));
        }),
        emit: Box::new(move |event, payload| held(&raised).push((event, payload))),
        sweep: Box::new(|_| ()),
        gauge: || None,
    });
    World { jobs, events }
});

impl World {
    /// Runs `f` on the UI thread and waits for it.
    fn with<R: Send + 'static>(&self, f: impl FnOnce(&mut Fake) -> R + Send + 'static) -> R {
        let (tx, rx) = mpsc::channel();
        self.jobs.send(Box::new(move |fake| drop(tx.send(f(fake))))).unwrap();
        let answer = rx.recv().unwrap();
        // The refresh comes after the job, so one more has to have run.
        let (tx, rx) = mpsc::channel();
        self.jobs.send(Box::new(move |_| tx.send(()).unwrap())).unwrap();
        rx.recv().unwrap();
        answer
    }

    /// A loaded tab, `more` changed.
    fn tab(&self, session: &str, more: impl FnOnce(&mut Tab) + Send + 'static) -> i32 {
        let session = session.to_string();
        self.with(move |fake| {
            let id = fake.add(&session, "https://a.test/");
            let tab = fake.tabs.iter_mut().find(|t| t.id == id).unwrap();
            tab.loading = false;
            more(tab);
            id
        })
    }

    fn said(&self, id: i32) -> Vec<String> {
        self.with(move |fake| fake.said.iter().filter(|s| s.0 == id).map(|s| s.1.clone()).collect())
    }

    fn events(&self, name: &str, session: &str) -> Vec<Value> {
        held(&self.events)
            .iter()
            .filter(|(event, payload)| *event == name && payload["sessionId"] == session)
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}

impl Fake {
    fn add(&mut self, session: &str, url: &str) -> i32 {
        self.next += 1;
        self.tabs
            .iter_mut()
            .filter(|t| t.session == session)
            .for_each(|t| t.active = false);
        self.tabs.push(Tab {
            id: self.next,
            session: session.into(),
            url: url.into(),
            title: "A".into(),
            loading: true,
            active: true,
            ..Tab::default()
        });
        self.next
    }

    fn say(&mut self, id: i32, what: impl Into<String>) {
        self.said.push((id, what.into()));
    }

    /// Loading reads true for a moment, as a real page's does.
    fn load(&mut self, id: i32) {
        self.tabs
            .iter_mut()
            .filter(|t| t.id == id)
            .for_each(|t| t.loading = true);
        let crashed = self.dies.contains(&id);
        let jobs = WORLD.jobs.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            let _ = jobs.send(Box::new(move |fake| {
                for tab in fake.tabs.iter_mut().filter(|t| t.id == id) {
                    (tab.loading, tab.waking, tab.crashed) = (false, false, false);
                }
            }));
            if crashed {
                std::thread::sleep(Duration::from_millis(60));
                let _ = jobs.send(Box::new(move |fake| {
                    fake.tabs
                        .iter_mut()
                        .filter(|t| t.id == id)
                        .for_each(|t| t.crashed = true);
                }));
            }
        });
    }
}

impl Pages for Fake {
    fn tabs(&self) -> Vec<Tab> {
        self.tabs.clone()
    }

    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String> {
        if url.contains("refused") {
            return Err("no room for a tab".into());
        }
        let id = tab.unwrap_or_else(|| self.add(session, url));
        for tab in self.tabs.iter_mut().filter(|t| t.id == id) {
            (tab.url, tab.discarded) = (url.into(), false);
        }
        self.say(id, format!("open {url}"));
        self.load(id);
        Ok(())
    }

    fn close(&mut self, id: i32) {
        if let Some(kept) = self.guarded.get(&id) {
            let tab = self.tabs.iter_mut().find(|t| t.id == id).unwrap();
            (tab.closing, tab.asks) = (!kept, !kept);
            return;
        }
        self.tabs.retain(|t| t.id != id || t.dialog);
    }

    fn activate(&mut self, id: i32) {
        let session = self.tabs.iter().find(|t| t.id == id).unwrap().session.clone();
        for tab in self.tabs.iter_mut().filter(|t| t.session == session) {
            tab.active = tab.id == id;
        }
    }

    fn nav(&mut self, id: i32, verb: &str) {
        self.say(id, verb);
        self.load(id);
    }

    fn discard(&mut self, id: i32) {
        self.tabs
            .iter_mut()
            .filter(|t| t.id == id)
            .for_each(|t| t.discarded = true);
    }

    fn wake(&mut self, id: i32) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.discarded) {
            (tab.discarded, tab.waking) = (false, true);
            self.say(id, "wake");
            self.load(id);
        }
    }

    fn zoom(&mut self, id: i32, percent: u32) -> Result<(), String> {
        self.say(id, format!("zoom {percent}"));
        Ok(())
    }

    fn cdp(&mut self, id: i32, method: &str, params: Value, done: Done) {
        self.say(id, method);
        if self.hang.contains(&id) {
            return self.unanswered.push(done);
        }
        if method == "Page.captureScreenshot"
            && let Some((left, trouble)) = self.trouble.get_mut(&id)
        {
            *left -= 1;
            let trouble = *trouble;
            if *left == 0 {
                self.trouble.remove(&id);
                match trouble {
                    Trouble::Lost => return self.unanswered.push(done),
                    Trouble::Refused => return done(Err("no".into())),
                    Trouble::Left => drop(self.moved.remove(&id)),
                }
            }
        }
        let script = params["expression"].as_str().unwrap_or_default().to_string();
        let value = |v: Value| Ok(json!({ "result": { "value": v } }));
        done(match method {
            "Page.captureScreenshot" => Ok(json!({ "data": TWO_BY_TWO })),
            "Runtime.evaluate" if script.contains("const close = ") => {
                self.moved.insert(id);
                self.say(id, "opened");
                value(json!(true))
            }
            "Runtime.evaluate" if script.contains("mark.close()") => {
                self.say(id, "closed");
                value(json!(self.moved.remove(&id)))
            }
            "Runtime.evaluate" if script.contains("scrollHeight") && script.contains("across") => {
                value(json!({ "width": 4, "height": 4, "screen": 2, "across": 2, "down": 2 }))
            }
            "Runtime.evaluate" if script.starts_with("[innerWidth") => value(json!(self.size.get(&id))),
            "Runtime.evaluate" if script.contains("mark.move(") => value(json!(self.moved.contains(&id))),
            // Where a click finds its element.
            "Runtime.evaluate" if params["expression"].as_str().unwrap().contains("elementFromPoint") => {
                Ok(json!({ "result": { "value": { "x": 4, "y": 5 } } }))
            }
            _ => Ok(json!({ "result": { "value": true } })),
        });
    }

    fn script(&mut self, id: i32, params: Value, done: Done) {
        self.say(id, "the agent's script");
        self.cdp(id, "Runtime.evaluate", params, done);
    }

    /// The page only says so later, as a real one does.
    fn lay_out(&mut self, id: i32, size: Option<Size>) {
        self.size.entry(id).or_insert_with(|| "pane".into());
        let asked = size.map_or("pane".into(), |s| format!("{}x{}", s.width, s.height));
        self.asked.insert(id, asked);
        let jobs = WORLD.jobs.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            // The last size asked for, whichever thread gets here first.
            let _ = jobs.send(Box::new(move |fake| {
                fake.size.insert(id, fake.asked[&id].clone());
            }));
        });
        self.say(
            id,
            match size {
                Some(s) => format!("size {}x{}@{}", s.width, s.height, s.scale),
                None => "size of the pane".into(),
            },
        );
    }

    fn keep_live(&mut self, id: i32, on: bool) {
        self.say(id, format!("live {on}"));
    }

    fn hold_frame(&mut self, id: i32, on: bool) {
        self.say(id, format!("hold {on}"));
    }

    fn close_session(&mut self, session: &str) {
        self.tabs.retain(|t| t.session != session);
    }
}

/// A PNG of a 2×2 screen.
const TWO_BY_TWO: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAD0lEQVR4nGMQAAMGBTAAAAaeASF4FLjKAAAAAElFTkSuQmCC";

fn session() -> String {
    uuid::Uuid::new_v4().to_string()
}

async fn verb(session: &str, action: BrowserAction) -> Result<String, String> {
    let step = BrowserRequest {
        session_id: session.into(),
        action,
    };
    match run(step).await {
        Response::Browser { output, .. } => Ok(output),
        Response::Error { message, .. } => Err(message),
        other => panic!("not a browser's answer: {other:?}"),
    }
}

/// `verb`, on the runtime the app runs them on.
fn step(session: &str, action: BrowserAction) -> Result<String, String> {
    LazyLock::force(&WORLD);
    VERBS.block_on(verb(session, action))
}

fn target(css: &str) -> Locator {
    Locator::Target { target: css.into() }
}

#[test]
fn open_answers_the_loaded_page_and_marks_its_tab() {
    let s = session();
    let url = "https://a.test/one".to_string();
    assert_eq!(
        step(&s, BrowserAction::Open { url }),
        Ok("A — https://a.test/one".into())
    );
    let driven = WORLD.events("browser_driven", &s);
    let tab = tabs_of(&s)[0].id;
    assert_eq!(
        (driven[0]["verb"].as_str(), &driven[0]["tab"]),
        (Some("open"), &json!(tab))
    );
    let last = driven.last().unwrap();
    assert_eq!((&last["verb"], &last["run"]), (&Value::Null, &driven[0]["run"]));
}

#[test]
fn an_open_that_fails_says_why() {
    let url = "https://refused.test".to_string();
    assert_eq!(
        step(&session(), BrowserAction::Open { url }),
        Err("no room for a tab".into())
    );
}

#[test]
fn two_tabs_opened_at_once_are_two() {
    let s = session();
    LazyLock::force(&WORLD);
    let new = |n: u32| BrowserAction::TabNew {
        url: Some(format!("https://a.test/{n}")),
    };
    let (one, two) = VERBS.block_on(async { tokio::join!(verb(&s, new(1)), verb(&s, new(2))) });
    let (one, two) = (one.unwrap(), two.unwrap());
    assert!(one.ends_with("/1") && two.ends_with("/2"), "{one} {two}");
    assert_eq!(tabs_of(&s).len(), 2);
}

#[test]
fn a_click_wakes_the_page_first_and_lets_it_go_after() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::Click { at: target("a") }).unwrap();
    let said = WORLD.said(id);
    let clicks = "Input.dispatchMouseEvent";
    assert_eq!(
        said,
        ["live true", "Runtime.evaluate", clicks, clicks, clicks, "live false"]
    );
}

#[test]
fn a_tab_of_another_task_is_neither_closed_nor_shown() {
    let (mine, theirs) = (session(), session());
    WORLD.tab(&mine, |_| {});
    let id = WORLD.tab(&theirs, |_| {});
    let refused = format!("no tab {id} in this session; `dray browser tab` lists them");
    assert_eq!(
        step(&mine, BrowserAction::TabClose { id: Some(id) }),
        Err(refused.clone())
    );
    assert_eq!(step(&mine, BrowserAction::TabSwitch { id }), Err(refused));
    assert_eq!(tabs_of(&theirs).len(), 1);
}

#[test]
fn a_screenshot_is_taken_behind_the_frame_on_screen() {
    let s = session();
    let id = WORLD.tab(&s, |t| t.shown = true);
    let (width, height) = (390, 844);
    step(&s, BrowserAction::SetViewport { width, height }).unwrap();
    let path = step(
        &s,
        BrowserAction::Screenshot {
            path: None,
            full: false,
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), STANDARD.decode(TWO_BY_TWO).unwrap());
    // How often it asks whether the page has its new size is no matter.
    let said = WORLD.said(id).into_iter().filter(|s| s != "Runtime.evaluate");
    let (live, said): (Vec<_>, Vec<_>) = said.partition(|s| s.starts_with("live"));
    let want = [
        "hold true",
        "size 390x844@1",
        "Page.captureScreenshot",
        "size of the pane",
        "hold false",
    ];
    assert_eq!(live, ["live true", "live false"]);
    assert_eq!(said, want);
    let shots = WORLD.events("browser_shooting", &s);
    assert_eq!((&shots[0]["shooting"], &shots[0]["tab"]), (&json!(true), &json!(id)));
    assert_eq!(
        (&shots[1]["shooting"], &shots[1]["shot"]),
        (&json!(false), &shots[0]["shot"])
    );
}

#[test]
fn a_tab_closing_answers_the_verb_waiting_on_it() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.hang.insert(id));
    let js = "1".to_string();
    let close = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        ask(move |pages| pages.close(id)).await
    };
    let (answer, _) = VERBS.block_on(async { tokio::join!(verb(&s, BrowserAction::Eval { js }), close) });
    assert_eq!(answer, Err("the tab closed before answering".into()));
}

#[test]
fn a_close_the_page_asks_about_is_never_called_closed() {
    let s = session();
    let close = |id| step(&s, BrowserAction::TabClose { id: Some(id) });
    let said = |kept: bool| {
        let id = WORLD.tab(&s, |_| {});
        WORLD.with(move |fake| fake.guarded.insert(id, kept));
        let answer = close(id).unwrap_err();
        assert_eq!(tabs_of(&s).iter().filter(|t| t.id == id).count(), 1);
        if !kept {
            assert_eq!(step(&s, BrowserAction::Reload), Err(answer.clone()));
            let url = "http://localhost/next".to_string();
            assert_eq!(step(&s, BrowserAction::Open { url }), Err(answer.clone()));
        }
        answer
    };
    assert!(said(false).contains("is asking the user whether to leave"));
    assert!(said(true).contains("the user chose to keep it"));
    let id = WORLD.tab(&s, |_| {});
    assert_eq!(close(id), Ok(format!("closed tab {id}")));
}

/// "Delete this project?", or "Leave site?" over a half-filled form: gone with
/// the tab, it would be answered for the reader.
#[test]
fn a_tab_whose_page_has_a_question_up_is_not_closed() {
    let s = session();
    let id = WORLD.tab(&s, |t| t.dialog = true);
    for action in [BrowserAction::TabClose { id: Some(id) }, BrowserAction::Close] {
        let said = step(&s, action).unwrap_err();
        assert!(said.contains("asking the user something"), "{said}");
    }
    assert_eq!(tabs_of(&s).len(), 1);
    WORLD.with(move |fake| fake.tabs.iter_mut().for_each(|t| t.dialog &= t.id != id));
    assert_eq!(
        step(&s, BrowserAction::TabClose { id: Some(id) }),
        Ok(format!("closed tab {id}"))
    );
}

/// Leave makes it the agent's own close, and Cancel leaves a tab it may lose like any other.
#[test]
fn a_close_the_reader_agreed_to_is_the_agents_own() {
    let lost_after = |cancel: bool| {
        let s = session();
        let id = WORLD.tab(&s, |_| {});
        WORLD.with(move |fake| fake.guarded.insert(id, false));
        step(&s, BrowserAction::TabClose { id: Some(id) }).unwrap_err();
        if cancel {
            WORLD.with(move |fake| {
                let tab = fake.tabs.iter_mut().find(|t| t.id == id).unwrap();
                (tab.closing, tab.asks) = (false, false);
            });
        }
        WORLD.with(move |fake| fake.tabs.retain(|t| t.id != id));
        step(&s, BrowserAction::Reload)
    };
    assert!(lost_after(false).unwrap_err().contains("you have no tab open"));
    assert!(lost_after(true).is_ok(), "the next verb opens it again");
}

#[test]
fn a_verb_wakes_a_discarded_tab_and_its_console_starts_empty() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    logged(id, true, "before".into());
    WORLD.with(move |fake| fake.discard(id));
    assert!(
        step(&s, BrowserAction::Tabs)
            .unwrap()
            .ends_with("(discarded, reloads when used)")
    );
    assert_eq!(step(&s, BrowserAction::Console), Ok("nothing logged".into()));
    assert_eq!(WORLD.said(id), ["wake"]);
    logged(id, true, "after".into());
    logged(id, false, "said".into());
    assert_eq!(step(&s, BrowserAction::Console), Ok("[error] after\n[log] said".into()));
}

#[test]
fn a_page_the_pane_is_waking_is_waited_for() {
    let s = session();
    let id = WORLD.tab(&s, |t| (t.loading, t.waking) = (true, true));
    WORLD.with(move |fake| fake.load(id));
    step(&s, BrowserAction::Eval { js: "1".into() }).unwrap();
    assert!(!tab(id).unwrap().waking);
}

#[test]
fn a_new_page_takes_back_a_capture_the_old_one_held() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.trouble.insert(id, (1, Trouble::Lost)));
    let gone = async {
        while pictures(id) < 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        navigated(id);
    };
    let shot = BrowserAction::Screenshot {
        path: None,
        full: false,
    };
    let (answer, ()) = VERBS.block_on(async { tokio::join!(verb(&s, shot), gone) });
    assert_eq!(answer, Err("the page navigated mid-capture".into()));
}

#[test]
fn settling_a_task_closes_its_tabs_alone() {
    let (settled, other) = (session(), session());
    WORLD.tab(&settled, |_| {});
    WORLD.tab(&other, |_| {});
    close_session(&settled);
    WORLD.with(|_| ());
    assert_eq!((tabs_of(&settled).len(), tabs_of(&other).len()), (0, 1));
}

#[test]
fn zeros_are_no_size() {
    let unset = json!({ "width": 0, "height": 0, "deviceScaleFactor": 0, "mobile": false });
    assert_eq!(size_of(&unset), None);
    let film = json!({ "width": 1440, "height": 900, "deviceScaleFactor": 2, "mobile": false });
    let size = Size {
        width: 1440,
        height: 900,
        scale: 2.0,
    };
    assert_eq!(size_of(&film), Some(size));
}

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

fn plain(id: i32) -> Tab {
    Tab {
        id,
        session: "s".into(),
        ..Tab::default()
    }
}

fn readers(id: i32) -> Tab {
    Tab {
        readers: true,
        ..plain(id)
    }
}

/// `tabs`, each last used at `at`, by an agent where `driven`.
fn used(tabs: &[Tab], at: Instant, driven: bool) -> HashMap<i32, Used> {
    tabs.iter().map(|t| (t.id, Used { at, driven })).collect()
}

fn due(tabs: &[Tab], used: &HashMap<i32, Used>, turns: &Turns, now: Instant) -> Vec<i32> {
    idle(tabs, used, turns, now).map(|t| t.id).collect()
}

fn running(on: bool) -> HashSet<String> {
    on.then(|| "s".to_string()).into_iter().collect()
}

#[test]
fn only_a_quiet_tab_is_discarded() {
    let start = Instant::now();
    let tabs = [
        plain(1),
        Tab {
            shown: true,
            ..plain(2)
        },
        Tab {
            loading: true,
            ..plain(3)
        },
        Tab {
            failed: true,
            ..plain(4)
        },
        Tab {
            discarded: true,
            ..plain(5)
        },
        // A pop-up and its opener, both open.
        plain(6),
        Tab {
            opener: Some(6),
            ..plain(7)
        },
        // One whose opener went is an ordinary tab.
        Tab {
            opener: Some(99),
            ..plain(8)
        },
        plain(9),
        Tab {
            asks: true,
            ..plain(10)
        },
        Tab {
            dialog: true,
            ..plain(11)
        },
    ];
    let mut used = used(&tabs, start, true);
    used.get_mut(&9).unwrap().at += SECOND;
    assert_eq!(due(&tabs, &used, &Turns::default(), start + 5 * MINUTE), [1, 8]);
}

#[test]
fn a_tab_the_reader_knows_sleeps_later_than_an_agents() {
    let start = Instant::now();
    let tabs = [plain(1), readers(2)];
    let at = |after: Duration| due(&tabs, &used(&tabs, start, true), &Turns::default(), start + after);
    assert!(at(5 * MINUTE - SECOND).is_empty());
    assert_eq!(at(5 * MINUTE), [1]);
    assert_eq!(at(15 * MINUTE - SECOND), [1]);
    assert_eq!(at(15 * MINUTE), [1, 2]);
}

#[test]
fn an_agents_page_waits_for_its_turn_to_end() {
    let start = Instant::now();
    // The last is the reader's alone, which no turn is about to go back to.
    let tabs = [plain(1), readers(2), readers(3)];
    let mut used = used(&tabs, start, true);
    used.get_mut(&3).unwrap().driven = false;
    let mut turns = Turns::default();
    turns.now(running(true), start);
    assert_eq!(due(&tabs, &used, &turns, start + 40 * MINUTE), [3]);

    let end = start + 41 * MINUTE;
    turns.now(running(false), end);
    assert_eq!(due(&tabs, &used, &turns, end + 5 * MINUTE - SECOND), [3]);
    // Heard again with nothing new, which is not another end.
    turns.now(running(false), end + 4 * MINUTE);
    assert_eq!(due(&tabs, &used, &turns, end + 5 * MINUTE), [1, 2, 3]);

    // The next turn, and another task's end, put nothing to sleep.
    turns.now(running(true), end + 5 * MINUTE);
    assert_eq!(due(&tabs, &used, &turns, end + 30 * MINUTE), [3]);
    turns.now(HashSet::from(["s".into(), "other".into()]), end + 30 * MINUTE);
    turns.now(running(true), end + 31 * MINUTE);
    assert_eq!(due(&tabs, &used, &turns, end + 60 * MINUTE), [3]);
}

#[test]
fn a_page_used_after_its_turn_counts_from_that_use() {
    let start = Instant::now();
    let tabs = [plain(1)];
    let mut turns = Turns::default();
    turns.now(running(true), start);
    turns.now(running(false), start + MINUTE);
    let used = used(&tabs, start + 3 * MINUTE, true);
    assert!(due(&tabs, &used, &turns, start + 7 * MINUTE).is_empty());
    assert_eq!(due(&tabs, &used, &turns, start + 8 * MINUTE), [1]);
}

const GB: u64 = 1 << 30;

#[test]
fn too_much_memory_takes_an_agents_pages_one_by_one_the_longest_unused_first() {
    let start = Instant::now();
    let mut tabs = [plain(1), plain(2), plain(3), plain(4)];
    let mut used = used(&tabs, start, true);
    for (id, after) in [(1, 30), (2, 10), (3, 20), (4, 31)] {
        used.get_mut(&id).unwrap().at += after * SECOND;
    }
    // The last was used a second too late to go.
    let now = start + 5 * MINUTE + 30 * SECOND;
    // Each holds 1 GB, and the browser half of one.
    let uses = |tabs: &[Tab]| tabs.iter().filter(|t| !t.discarded).count() as u64 * GB + GB / 2;
    let mut went = Vec::new();
    while let Some(id) = too_much(&tabs, &used, Some(uses(&tabs)), now, |_| true).map(|t| t.id) {
        went.push(id);
        tabs.iter_mut().find(|t| t.id == id).unwrap().discarded = true;
    }
    assert_eq!(went, [2, 3, 1]);

    // With more than that still in use, and no such page left.
    assert!(too_much(&tabs, &used, Some(9 * GB), now, |_| true).is_none());
}

#[test]
fn a_page_goes_only_over_the_limit_and_only_where_the_memory_is_known() {
    let start = Instant::now();
    let tabs = [plain(1)];
    let used = used(&tabs, start, true);
    let goes = |memory| too_much(&tabs, &used, memory, start + 5 * MINUTE, |_| true).is_some();
    assert!(!goes(None) && !goes(Some(2 * GB)));
    assert!(goes(Some(2 * GB + 1)));
}

#[test]
fn too_much_memory_spares_every_page_in_use() {
    let start = Instant::now();
    let spared = [
        readers(1),
        Tab {
            shown: true,
            ..plain(2)
        },
        Tab {
            loading: true,
            ..plain(3)
        },
        Tab {
            failed: true,
            ..plain(4)
        },
        Tab {
            discarded: true,
            ..plain(5)
        },
        plain(6),
        Tab {
            opener: Some(6),
            ..plain(7)
        },
        Tab { asks: true, ..plain(8) },
        Tab {
            dialog: true,
            ..plain(9)
        },
        plain(10),
    ];
    // The last is recorded, or has a command out.
    let free = |t: &&Tab| t.id != 10;
    let now = start + 60 * MINUTE;
    let used = used(&spared, start, true);
    let went = |tabs: &[Tab]| too_much(tabs, &used, Some(9 * GB), now, free).map(|t| t.id);
    assert_eq!(went(&spared), None);
    // On its own, and not half of a pop-up, each of the plain ones would go.
    assert_eq!(went(&[plain(6)]), Some(6));
}

#[test]
fn a_page_taken_in_a_turn_is_told_of_once() {
    const LINE: &str = "was put to sleep to save memory and has loaded anew";
    let take = |id| {
        WORLD.with(move |fake| {
            held(&TAKEN).insert(id);
            fake.discard(id);
        })
    };
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    take(id);
    // What only lists the tabs wakes none, and has nothing to tell.
    assert!(!step(&s, BrowserAction::Tabs).unwrap().contains(LINE));
    let eval = || step(&s, BrowserAction::Eval { js: "1".into() }).unwrap();
    let (first, second) = (eval(), eval());
    assert_eq!(first.lines().count(), second.lines().count() + 1, "{first}");
    assert!(first.starts_with(&format!("Tab {id}'s page {LINE}")), "{first}");
    assert!(first.ends_with(&second) && !second.contains(LINE), "{second}");

    // The reader woke it first, or the agent goes elsewhere in it.
    take(id);
    WORLD.with(move |fake| fake.wake(id));
    assert!(eval().contains(LINE));
    take(id);
    let url = "https://a.test/two".to_string();
    assert!(step(&s, BrowserAction::Open { url }).unwrap().contains(LINE));
    assert!(!eval().contains(LINE));

    // One that sleeps as its turn is long over says nothing, as ever.
    WORLD.with(move |fake| fake.discard(id));
    assert!(!eval().contains(LINE));

    // Closed, it has nothing left to tell.
    take(id);
    step(&s, BrowserAction::TabClose { id: Some(id) }).unwrap();
    assert!(!held(&TAKEN).contains(&id));
}

#[test]
fn a_command_that_fails_on_a_page_taken_says_both() {
    let said = told_taken(3, Err("nothing matches @e4".into())).unwrap_err();
    assert!(
        said.starts_with("nothing matches @e4\nTab 3's page was put to sleep"),
        "{said}"
    );
    let (_, data) = told_taken(3, Ok(("1".into(), json!({ "value": 1 })))).unwrap();
    assert!(data["value"] == 1 && data["notice"].as_str().is_some_and(|n| n.contains("@refs")));
}

#[test]
fn a_verb_marks_its_tab_as_driven_and_a_look_does_not() {
    let s = session();
    let seen = WORLD.tab(&s, |t| t.shown = true);
    let driven = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::Eval { js: "1".into() }).unwrap();
    WORLD.with(|fake| sweep(fake, None));
    let of = |id: i32| held(&USED)[&id].driven;
    assert_eq!((of(seen), of(driven)), (false, true));
    // Left alone since, and still known for the agent's as it goes off screen or reloads.
    WORLD.with(move |fake| fake.tabs.iter_mut().find(|t| t.id == driven).unwrap().shown = true);
    WORLD.with(move |fake| fake.tabs.iter_mut().find(|t| t.id == driven).unwrap().shown = false);
    assert!(of(driven));
}

#[test]
fn a_call_the_engine_drops_fails_at_once() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.hang.insert(id));
    let lose = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        ask(move |pages| pages.cdp(id, "lost", Value::Null, Box::new(|_| ()))).await
    };
    let drop_them = || WORLD.jobs.send(Box::new(|fake| fake.unanswered.clear())).unwrap();
    let js = "1".to_string();
    let (answer, _) = VERBS.block_on(async {
        tokio::join!(verb(&s, BrowserAction::Eval { js }), async {
            lose.await.unwrap();
            drop_them();
        })
    });
    assert_eq!(answer, Err("the tab closed before answering".into()));
}

#[test]
fn a_page_still_waking_reads_as_loading() {
    let s = session();
    let id = WORLD.tab(&s, |t| t.waking = true);
    assert!(tab_state(id).unwrap().2);
}

const WHOLE: BrowserAction = BrowserAction::Screenshot { path: None, full: true };

/// How many pictures the engine was asked for.
fn pictures(id: i32) -> usize {
    let said = WORLD.said(id);
    said.iter().filter(|s| *s == "Page.captureScreenshot").count()
}

fn is_moved(id: i32) -> bool {
    WORLD.with(move |fake| fake.moved.contains(&id))
}

#[test]
fn a_page_wider_than_the_screen_is_pictured_whole_and_put_back() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    let path = step(&s, WHOLE).unwrap();
    let png = std::fs::read(path).unwrap();
    // One to settle the size, then two across and two down.
    assert_eq!((&png[16..24], pictures(id)), (&[0, 0, 0, 4, 0, 0, 0, 4][..], 5));
    assert!(!is_moved(id));
}

#[test]
fn a_whole_page_picture_that_fails_puts_the_page_back() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.trouble.insert(id, (3, Trouble::Refused)));
    assert_eq!(step(&s, WHOLE), Err("no".into()));
    assert_eq!(pictures(id), 3);
    assert!(!is_moved(id));
}

#[test]
fn a_whole_page_picture_stops_at_a_page_it_did_not_open() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.trouble.insert(id, (3, Trouble::Left)));
    assert_eq!(step(&s, WHOLE), Err("the page navigated mid-capture".into()));
    assert_eq!(pictures(id), 3);
}

#[test]
fn a_navigation_ends_a_whole_page_picture_and_what_it_was_waiting_on() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.trouble.insert(id, (2, Trouble::Lost)));
    let gone = async {
        while pictures(id) < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        navigated(id);
    };
    let (answer, ()) = VERBS.block_on(async { tokio::join!(verb(&s, WHOLE), gone) });
    assert_eq!(answer, Err("the page navigated mid-capture".into()));
    let closed = || WORLD.said(id).iter().any(|s| s == "closed");
    // The verb is answered at once, and the capture ends beside it.
    for _ in 0..50 {
        if closed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(closed() && !is_moved(id));
    assert_eq!(pictures(id), 2);
}

#[test]
fn a_navigation_before_a_picture_starts_still_ends_it() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    let shot = full::begin(id);
    full::stop(id);
    let answer = VERBS.block_on(full::capture(shot));
    assert_eq!(answer, Err("the page navigated mid-capture".into()));
    assert_eq!(pictures(id), 0);
}

#[test]
fn a_picture_ending_late_leaves_the_next_one_be() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    let old = full::begin(id);
    let new = full::begin(id);
    let ended = VERBS.block_on(full::capture(old));
    assert!(ended.is_err());
    assert!(VERBS.block_on(full::capture(new)).is_ok());
}

#[test]
fn a_page_is_laid_out_once_it_says_so() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.size.insert(id, "pane".into()));
    let says = move || WORLD.with(move |fake| fake.size[&id].clone());
    let lay = |size: Option<Size>| {
        let (tx, rx) = mpsc::channel();
        let since = Instant::now();
        lay_out(id, size, move |_| tx.send(()).unwrap());
        rx.recv().unwrap();
        since.elapsed()
    };
    let phone = Some(Size {
        width: 390,
        height: 844,
        scale: 1.0,
    });
    lay(phone);
    assert_eq!(says(), "390x844");
    // Already that size, so nothing to wait for.
    assert!(lay(phone) < Duration::from_millis(100));
    lay(None);
    assert_eq!(says(), "pane");
}

#[test]
fn a_page_that_was_filled_in_is_closed_to_every_verb() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    // The agent was on it before the reader filled it in.
    step(&s, BrowserAction::Reload).unwrap();
    WORLD.with(move |fake| {
        fake.tabs.iter_mut().find(|t| t.id == id).unwrap().filled = true;
        fake.said.retain(|said| said.0 != id);
    });
    let url = "https://b.test/".into();
    let mut verbs = vec![
        BrowserAction::Open { url },
        BrowserAction::Back,
        BrowserAction::Forward,
        BrowserAction::Reload,
        BrowserAction::Close,
        BrowserAction::TabClose { id: Some(id) },
    ];
    verbs.extend(on_the_page());
    for verb in verbs {
        let named = format!("{verb:?}");
        assert_eq!(step(&s, verb), Err(FILLED.into()), "{named}");
    }
    assert!(reached(id).is_empty(), "{:?}", reached(id));
    assert_eq!(tabs_of(&s).len(), 1);
}

/// What a tab's page was asked, past how it is shown.
fn reached(id: i32) -> Vec<String> {
    let quiet = |said: &String| ["live", "hold", "size"].iter().any(|with| said.starts_with(with));
    WORLD.said(id).into_iter().filter(|said| !quiet(said)).collect()
}

/// The verbs that ask something of the page a tab shows.
fn on_the_page() -> Vec<BrowserAction> {
    use dray_proto::{Get, Is};
    let at = || target("input");
    let text = || String::from("a");
    vec![
        BrowserAction::Snapshot {
            interactive: true,
            compact: false,
            selector: None,
        },
        BrowserAction::Click { at: at() },
        BrowserAction::DblClick { at: at() },
        BrowserAction::Focus { at: at() },
        BrowserAction::Hover { at: at() },
        BrowserAction::Type { at: at(), text: text() },
        BrowserAction::Fill { at: at(), text: text() },
        BrowserAction::Press { key: text() },
        BrowserAction::Check { at: at() },
        BrowserAction::Uncheck { at: at() },
        BrowserAction::Select {
            at: at(),
            value: text(),
        },
        BrowserAction::Scroll {
            direction: "down".into(),
            amount: 10.0,
        },
        BrowserAction::ScrollIntoView { at: at() },
        BrowserAction::Get {
            what: Get::Value,
            at: Some(at()),
        },
        BrowserAction::Get {
            what: Get::Text,
            at: None,
        },
        BrowserAction::Is {
            what: Is::Visible,
            at: at(),
        },
        BrowserAction::Wait {
            selector: Some("input".into()),
            ms: None,
            url: None,
            text: None,
            load: None,
        },
        BrowserAction::Screenshot {
            path: None,
            full: false,
        },
        BrowserAction::Screenshot { path: None, full: true },
        BrowserAction::Eval { js: "1".into() },
    ]
}

fn crash(id: i32) {
    WORLD.with(move |fake| fake.tabs.iter_mut().find(|t| t.id == id).unwrap().crashed = true);
}

#[test]
fn a_page_that_crashed_says_so_to_every_verb_until_it_is_loaded_again() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::Reload).unwrap();
    logged(id, true, "out of memory".into());
    WORLD.with(move |fake| fake.said.retain(|said| said.0 != id));
    crash(id);
    let what = dray_proto::Get::Title;
    let start = Instant::now();
    for verb in on_the_page().into_iter().chain([
        BrowserAction::Get { what, at: None },
        BrowserAction::Zoom { percent: 50 },
        BrowserAction::RecordStart,
    ]) {
        let named = format!("{verb:?}");
        assert_eq!(step(&s, verb), Err(crashed(id)), "{named}");
    }
    assert!(start.elapsed() < Duration::from_secs(5), "one waited on the page");
    assert!(reached(id).is_empty(), "{:?}", reached(id));
    // What it logged may say why, and its tab is like any other.
    assert_eq!(step(&s, BrowserAction::Errors), Ok("[error] out of memory".into()));
    step(&s, BrowserAction::Tabs).unwrap();
    step(&s, BrowserAction::TabSwitch { id }).unwrap();

    step(&s, BrowserAction::Reload).unwrap();
    assert_eq!(step(&s, BrowserAction::Eval { js: "1".into() }), Ok("true".into()));
    crash(id);
    let url = "https://b.test/".to_string();
    step(&s, BrowserAction::Open { url }).unwrap();
    crash(id);
    step(&s, BrowserAction::Back).unwrap();
}

#[test]
fn a_page_that_crashes_under_a_verb_is_no_success() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    WORLD.with(move |fake| fake.dies.insert(id));
    assert_eq!(step(&s, BrowserAction::Reload), Err(crashed(id)));
    assert_eq!(step(&s, BrowserAction::Reload), Err(crashed(id)), "again at once");
    let url = "https://b.test/".to_string();
    assert_eq!(step(&s, BrowserAction::Open { url }), Err(crashed(id)));
    // Another tab is none the worse.
    let other = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::TabSwitch { id: other }).unwrap();
    assert_eq!(step(&s, BrowserAction::Eval { js: "1".into() }), Ok("true".into()));
}

#[test]
fn a_filled_page_leaves_the_other_tabs_to_agents() {
    let s = session();
    let filled = WORLD.tab(&s, |t| t.filled = true);
    let url = Some("https://b.test/".to_string());
    step(&s, BrowserAction::TabNew { url }).unwrap();
    assert_eq!(step(&s, BrowserAction::Eval { js: "1".into() }), Ok("true".into()));
    WORLD.with(move |fake| fake.tabs.iter_mut().find(|t| t.id == filled).unwrap().filled = false);
    step(&s, BrowserAction::TabSwitch { id: filled }).unwrap();
    assert_eq!(step(&s, BrowserAction::Eval { js: "1".into() }), Ok("true".into()));
}

/// The reader sees the page again, at the pane's size, to send the form.
#[test]
fn a_recording_ends_when_its_page_is_filled_in() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::RecordStart).unwrap();
    assert_eq!(WORLD.events("browser_recording", &s).last().unwrap()["tab"], id);
    WORLD.with(move |fake| fake.tabs.iter_mut().find(|t| t.id == id).unwrap().filled = true);
    assert!(WORLD.events("browser_recording", &s).last().unwrap()["tab"].is_null());
    let said = WORLD.said(id);
    assert!(said.iter().any(|said| said == "size of the pane"), "{said:?}");
    step(&s, BrowserAction::Reload).unwrap_err();
    let stop = || step(&s, BrowserAction::RecordStop { name: None });
    assert_eq!(stop(), Err(CUT_SHORT.into()));
    assert_eq!(stop(), Err(FILLED.into()));
}

#[test]
fn only_the_agents_own_script_is_said_to_be_one() {
    let s = session();
    let id = WORLD.tab(&s, |_| {});
    step(&s, BrowserAction::Click { at: target("a") }).unwrap();
    assert!(!WORLD.said(id).iter().any(|said| said == "the agent's script"));
    step(&s, BrowserAction::Eval { js: "1".into() }).unwrap();
    assert!(WORLD.said(id).iter().any(|said| said == "the agent's script"));
}
