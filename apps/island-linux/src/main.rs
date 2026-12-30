//! Dray Island on Linux and Windows: GPUI draws the panel and the pill,
//! `server` keeps a socket to This computer's `dray --serve`, and `sys` —
//! X11 or Win32 — watches for the reader's modifier tapped alone. See PLAN.md.

// A release on Windows is a GUI binary, or the app's child would open a console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod asks;
mod bots;
mod bubbles;
mod capture;
mod draft;
mod fluid;
mod history;
mod icons;
mod input;
mod markdown;
mod newtask;
mod orb;
mod overlay;
mod panel;
mod pictures;
mod prefs;
mod server;
mod sound;
mod speech;
mod tap;
mod tools;
mod transcript;
mod voice;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod sys;
#[cfg(windows)]
#[path = "win.rs"]
mod sys;

use asks::{Ask, AskKind, Asks};
use draft::{Draft, Field, Pinned, Target};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, AppContext, Bounds, Entity, Pixels, QuitMode, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, px, size,
};
use input::TextInput;
use panel::{Panel, Pill};
use prefs::Placement;
use serde_json::json;
use server::{Session, Update};
use std::time::Duration;

/// The Mac panel's composer width, so both islands read alike.
pub const WIDTH: f32 = 520.;
/// The panel before it has measured what it draws.
const HEIGHT: f32 = 128.;
/// The pill before it has measured its words.
const PILL: (f32, f32) = (260., 40.);
/// Clear room around a see-through window for the card's shadow, and at the
/// top for the notch shape's flared ears: the Mac's `shadowRoom` and `ear`.
pub const ROOM: f32 = 12.;
/// Clear of a dock at the bottom when there is no room to stand off in.
const GAP: f32 = 8.;
/// How long a pointer rests on the pill before the cards open, as on the Mac.
const DWELL: Duration = Duration::from_millis(150);
/// How long the last answer's word stays before the panel closes.
const FLASH: Duration = Duration::from_millis(900);
/// What a dictation with no model says. Dray on Windows hides its
/// Transcription tab (#1425), so there is no Settings to send the reader to.
const NEEDS_MODEL: &str = if cfg!(windows) {
    "Dictation isn't in Dray on Windows yet."
} else {
    "Pick a dictation model in Dray → Settings → Transcription."
};
/// How long news lights the pill's edge.
const GLOW: Duration = Duration::from_secs(2);

/// GPUI reports its own failures — a renderer that would not resize, a
/// device lost — through `log`, which goes nowhere without a logger: its
/// warnings and errors land in `island.log` with ours.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        meta.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("island: {} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

enum Msg {
    /// The reader's key alone: tapped, or pressed and held, or broken by a chord.
    Key(tap::Edge),
    /// The voice's worker: a reply sounded, ended or never will.
    Voice(voice::Event),
    /// Dray's Settings changed a Labs switch: read them again, showing nothing.
    Labs,
    /// The screenshot key.
    Capture,
    /// Shift alone held, or let go: the pen armed while dictating.
    Shift(bool),
    Server(Update),
    /// Dray says a session finished where its banner would have, or with
    /// `note` what a bot's tasks wait on, and `rows` those tasks.
    Done { id: String, note: Option<String>, rows: Vec<bots::WaitingTask> },
    /// Dray's Settings changed a pick: read the prefs again and show it.
    Prefs,
    /// Esc or Super+⏎ under the done pill.
    DoneKey(sys::DoneKey),
    /// Dray quit: the island does not outlive it.
    Quit,
}

#[derive(Clone, Debug, Default)]
enum Link {
    #[default]
    Connecting,
    Up,
    Unreachable,
    Refused(String),
}

/// What the reader has done with the card on screen: which question, what
/// was picked or typed. Keyed on the ask, so answers never carry over.
#[derive(Default)]
pub struct Card {
    pub ask_id: String,
    pub index: usize,
    pub picks: Vec<Vec<String>>,
    pub inputs: Vec<Entity<TextInput>>,
    /// The free-text box is open; until clicked it is a button, so the card
    /// never opens with the caret in it and digits stay picks.
    pub editing: bool,
    pub show_command: bool,
    /// An answer is on its way.
    pub busy: bool,
}

/// Everything the panel and pill draw, kept apart from their windows: those
/// are made on each open and dropped on each close, and this lives for the
/// process.
#[derive(Default)]
pub struct Island {
    link: Link,
    sessions: Vec<Session>,
    placement: Placement,
    window: Option<WindowHandle<Panel>>,
    /// The panel's native window, and whoever had the keyboard before it took it.
    focus: Option<(sys::Wid, sys::Wid)>,
    wid: Option<sys::Wid>,
    pill_wid: Option<sys::Wid>,
    /// A compositor runs, so windows can be see-through and the card drawn
    /// in its Mac shape with its shadow. Read at each open.
    pub glass: bool,
    pub menu: bool,
    server: Option<server::Server>,
    pub asks: Asks,
    pill: Option<WindowHandle<Pill>>,
    /// The session whose card is up, picked from the list; the oldest when unpicked.
    pub ask_tab: Option<String>,
    /// The waiting sessions drawn as a list in place of the card.
    pub listed: bool,
    pub card: Card,
    /// The last answer's word, drawn while the panel closes on it.
    pub flash: Option<&'static str>,
    /// Counts flashes, so a timer closes only on the one it was started for.
    flash_clock: u64,
    /// Why the last answer did not land.
    pub notice: Option<String>,
    pub glowing: bool,
    glow_clock: u64,
    pill_hovered: bool,
    hover_clock: u64,
    /// Made at start, since its text boxes need the app: always `Some` after.
    draft: Option<Draft>,
    /// The pill opened the panel, whose whole point is the cards: they show
    /// even over a draft under way.
    pub cards_first: bool,
    /// Asking Dray which session its window has open, before the panel shows.
    asking_app: bool,
    /// A tap landed while asking: the double tap that opens listening.
    dictate_on_open: bool,
    /// The orb's motion, one for the process, as the Mac's `OrbClock` is.
    pub motion: orb::Motion,
    /// The orb's last frame, kept to draw again while it holds still and to
    /// drop from the window's atlas once replaced.
    pub orb_image: Option<(u64, std::sync::Arc<gpui::RenderImage>)>,
    pub retired_images: Vec<std::sync::Arc<gpui::RenderImage>>,
    /// The pointer is on the orb, which shows the clock beside it.
    pub orb_hovered: bool,
    /// The panel's layout, the reader's pick from the right-click menu.
    pub mode: prefs::Mode,
    /// A screenshot under way: its overlay's state, and the run around it.
    pub shooting: Option<overlay::Shooting>,
    shot: Option<ShotRun>,
    /// Ink on the live screen while dictating, and its overlay.
    pub inking: Option<overlay::Inking>,
    ink_window: Option<(WindowHandle<overlay::InkOverlay>, Option<sys::Wid>)>,
    /// The full screen the ink is drawn over where there is no compositor.
    ink_still: Option<image::RgbaImage>,
    /// The moment being drawn: the row held for it and the cut placing the
    /// words said before it.
    moment: Option<Moment>,
    rest_clock: u64,
    /// "Hold Shift to draw" in the recording tools, for a reader's first
    /// dictations, until the first stroke.
    pub draw_hint: bool,
    /// The pointer is on the camera, which shows its key beside it.
    pub camera_hovered: bool,
    /// Sessions that finished while Dray was out of sight, newest last: the
    /// done pill, in place of Dray's banner, until its clock runs out.
    pub done: Vec<String>,
    /// Finished while the panel or the attention pill covered the done pill,
    /// so not yet seen: kept when the cover goes, where the rest are spent.
    unseen_done: std::collections::HashSet<String>,
    /// One finished under an open panel: announced when it closes.
    held_done: bool,
    done_clock: u64,
    /// The pointer is on the done pill, which holds it up and lists several.
    pub done_hovered: bool,
    pub done_expanded: bool,
    collapse_clock: u64,
    /// What a session in `done` says in place of "Done": a bot's "2 tasks waiting on you".
    pub notes: std::collections::HashMap<String, String>,
    /// The tasks behind a bot's note, its card's rows, which the pill grows into under the pointer.
    pub waiting: std::collections::HashMap<String, Vec<bots::WaitingTask>>,
    /// A waiting card's merge, by task id: its confirm, the merge running, why it failed.
    pub merges: std::collections::HashMap<String, MergeState>,
    /// This computer's bots, whose chats draw their face and name.
    pub bots: Vec<bots::Bot>,
    /// Esc and Super+⏎, held while the done pill is up.
    done_keys: Option<sys::DoneKeys>,
    /// The sender the done pill's keys report through.
    tx: Option<mpsc::UnboundedSender<Msg>>,
    /// The panel stepped aside for a screenshot and comes back after it: not
    /// a close the reader made, so what it covered is neither shown nor spent.
    stepped_aside: bool,
    /// The panel took the keyboard when it opened; a held key's or a voice's visit never does.
    keyed: bool,
    /// Labs' switches, as Dray's Settings last wrote them.
    pub labs: Labs,
    /// Bots' replies read aloud; made at start, so always `Some` after.
    pub voice: Option<voice::Voice>,
    /// Finished replies on screen, and their window.
    pub bubbles: bubbles::Bubbles,
    bubbles_window: Option<(WindowHandle<bubbles::BubblesView>, Option<sys::Wid>)>,
    /// Each bubble's place on the screen, in GPUI pixels, and whether the window takes the mouse.
    pub bubble_rects: Vec<Bounds<Pixels>>,
    bubbles_mouse: bool,
    /// When a turn's reply last became a bubble or a voice, so Dray's Done for
    /// that turn is not shown twice.
    replied: std::collections::HashMap<String, std::time::Instant>,
    /// The reader's key went down alone, counted, so a hold's timer fires
    /// only for the press it was started by.
    key_down: Option<u64>,
    key_clock: u64,
    /// A hold under way.
    hold: Option<HoldRun>,
    /// The next send pinned is a held key's.
    quiet_next: bool,
    /// The hold opened the panel, so letting go of nothing puts it away again.
    hold_opened: bool,
    /// A held key's visit: listening, transcribing and sending draw on the
    /// face alone, never the panel. Cleared by the next open.
    pub holding: bool,
    /// The panel is up only for the voice: a held send's turn, or its reply read aloud.
    voice_opened: bool,
    /// Dray was in front at the last look while the voice had something to say.
    dray_front: bool,
    voice_watch: bool,
    /// The last turns shown over the draft, the reader's pick.
    pub transcript: bool,
    /// The sessions whose events are held: those looked at since the panel
    /// opened, and the picked one while it is shut.
    pub transcripts: std::collections::HashMap<String, transcript::Held>,
    /// Prompts held for each running turn, and a count of their changes.
    pub queued: std::collections::HashMap<String, Vec<transcript::Queued>>,
    pub queued_rev: u64,
    /// Counts connections, since a transcript read on the last one may have missed events.
    connection: u64,
}

/// Labs, each off until turned on in Dray's Settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Labs {
    pub hold: bool,
    pub voice: bool,
    pub bubbles: bool,
}

impl Labs {
    fn read() -> Self {
        Self { hold: prefs::lab("hold"), voice: prefs::lab("voice"), bubbles: prefs::lab("bubbles") }
    }
}

/// A hold under way: when the key went down, whether its setup — the panel,
/// Dray's open chat, the microphone — has run, and how it ended, which waits
/// on the setup.
struct HoldRun {
    start: std::time::Instant,
    set_up: bool,
    ended: Option<HoldEnd>,
}

#[derive(Clone, Copy)]
enum HoldEnd {
    Released(Duration),
    Cancelled,
}

/// A bot's waiting notice as Dray writes it down the pipe.
#[derive(serde::Deserialize)]
struct Waiting {
    id: String,
    note: String,
    #[serde(default)]
    rows: Vec<bots::WaitingTask>,
}

/// One waiting card's Merge: picking the method, landing, or why it did not.
#[derive(Clone, Debug, Default)]
pub struct MergeState {
    pub confirming: bool,
    pub merging: bool,
    pub failed: Option<String>,
}

/// One screenshot's run: the row held for it, whether dictation was
/// recording (the panel stays up over the overlay) or the panel was open
/// (it steps aside and comes back), and the cut placing words said before it.
struct ShotRun {
    slot: u64,
    recording: bool,
    was_open: bool,
    cut: Option<futures::channel::oneshot::Receiver<()>>,
    window: Option<(WindowHandle<overlay::CaptureOverlay>, Option<sys::Wid>)>,
    /// Whoever had the keyboard before the overlay took it.
    focus_before: Option<sys::Wid>,
}

struct Moment {
    slot: u64,
    cut: Option<futures::channel::oneshot::Receiver<()>>,
}

impl Island {
    pub fn draft(&self) -> &Draft {
        self.draft.as_ref().expect("made at start")
    }

    pub fn draft_mut(&mut self) -> &mut Draft {
        self.draft.as_mut().expect("made at start")
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.session_id == id)
    }

    /// The switcher's rows for the search typed so far.
    pub fn listed(&self, cx: &App) -> Vec<&Session> {
        draft::listed(&self.sessions, &self.bots, self.draft().search.read(cx).text(), &draft::stale_line())
    }

    /// The card the panel draws in place of the draft: held back while the
    /// reader is busy in it, unless they came for the cards.
    pub fn card_up(&self, cx: &App) -> Option<(String, Ask)> {
        if self.flash.is_some() || (!self.cards_first && self.draft().busy(cx)) {
            return None;
        }
        self.current()
    }

    pub fn title(&self, session_id: &str) -> String {
        self.sessions
            .iter()
            .find(|s| s.session_id == session_id)
            .map(|s| s.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Session".into())
    }

    /// The card the panel draws: the picked session's oldest ask, so
    /// answering one moves to the next.
    pub fn current(&self) -> Option<(String, Ask)> {
        let keys = self.asks.attention();
        let key = self.ask_tab.clone().filter(|k| keys.contains(k)).or_else(|| keys.first().cloned())?;
        let ask = (*self.asks.waiting(&key).first()?).clone();
        Some((key, ask))
    }

    /// The bot whose chat this session is: one running in its folder.
    pub fn bot(&self, session_id: &str) -> Option<&bots::Bot> {
        let cwd = &self.session(session_id)?.cwd;
        self.bots.iter().find(|b| &b.path == cwd)
    }

    /// Its bot is filed in another space than the one Dray shows. Read afresh,
    /// since Dray writes it as either moves.
    fn hushed(&self, session_id: &str) -> bool {
        let quiet = prefs::get::<String>("quietBots").unwrap_or_default();
        self.bot(session_id).is_some_and(|b| quiet.split(' ').any(|id| id == b.id))
    }

    /// A bot's reply will be read aloud, which says it is done as the done pill would.
    pub fn speaks(&self) -> bool {
        self.labs.voice && voice::installed()
    }

    /// The picked chat's bot is reading its reply aloud, which the panel draws as it draws recording.
    pub fn speaking(&self) -> bool {
        let Some(v) = &self.voice else { return false };
        v.state() != voice::State::Idle && !v.paused && v.front().map(|r| r.key.as_str()) == self.draft().session()
    }

    /// A held send's turn is running in the picked chat: the face waits, small, for the reply.
    pub fn awaiting(&self) -> bool {
        let waiting = self.voice.as_ref().and_then(|v| v.waiting_key());
        waiting.is_some() && waiting == self.draft().session() && !self.speaking() && self.draft().dictation == orb::Dictation::Idle
    }

    /// The panel is the face alone: a hold under way, or a reply being read
    /// out or waited on. A card waiting on the reader, or a draft they are
    /// writing, is never hidden behind it.
    pub fn avatar_only(&self, cx: &App) -> bool {
        if self.current().is_some() && !self.holding {
            return false;
        }
        let d = self.draft();
        self.holding || ((self.speaking() || self.awaiting()) && d.rows.is_empty() && d.typing.read(cx).text().is_empty())
    }

    /// Drops the notes and rows of sessions no longer in `done`, so a later
    /// plain finish cannot bring an old notice back.
    fn prune_done(&mut self) {
        let done = &self.done;
        self.notes.retain(|k, _| done.contains(k));
        self.waiting.retain(|k, _| done.contains(k));
        let tasks: Vec<&str> = self.waiting.values().flatten().map(|t| t.id.as_str()).collect();
        self.merges.retain(|k, _| tasks.contains(&k.as_str()));
    }

    fn status_of(&self, session_id: &str) -> Option<&str> {
        self.sessions.iter().find(|s| s.session_id == session_id).map(|s| s.status.as_str())
    }

    /// Applies one update; `true` where an ask arrived that the island had
    /// not seen, which is news.
    fn apply(&mut self, update: Update) -> bool {
        match update {
            Update::Unreachable => self.link = Link::Unreachable,
            Update::Refused(why) => self.link = Link::Refused(why),
            Update::Sessions(list) => {
                self.link = Link::Up;
                self.sessions = list;
            }
            // A settle from the CLI arrives as a changed entry, archived.
            Update::Session(s) if s.archived == Some(true) => self.sessions.retain(|o| o.session_id != s.session_id),
            Update::Session(s) => match self.sessions.iter_mut().find(|o| o.session_id == s.session_id) {
                Some(old) => *old = s,
                None => {
                    // `bots_changed` comes from the CLI alone, and a bot the app made is first seen as its chat.
                    if !self.bots.iter().any(|b| b.path == s.cwd)
                        && let Some(server) = &self.server
                    {
                        server.list_bots();
                    }
                    self.sessions.push(s)
                }
            },
            Update::Status { session_id, status, modified } => {
                let ended = status != "in_progress";
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == session_id) {
                    s.status = status;
                    if let Some(m) = modified {
                        s.modified = m;
                    }
                }
                if ended {
                    self.asks.strand(&session_id);
                }
            }
            Update::Title { session_id, title } => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == session_id) {
                    s.title = title;
                }
            }
            Update::Live { asks, tasks, queued } => {
                self.connection += 1;
                self.queued = queued.into_iter().filter(|(_, held)| !held.is_empty()).collect();
                self.queued_rev += 1;
                return self.asks.replace(asks, tasks);
            }
            Update::Asked(ask) => return self.asks.add(ask),
            Update::Decided { session_id, request_id } => self.asks.decided(&session_id, &request_id),
            Update::Tasks { session_id, count } => {
                let busy = self.status_of(&session_id) == Some("in_progress");
                self.asks.set_tasks(&session_id, count, busy);
            }
            Update::Bots(list) => self.bots = list,
            // Read in `heard` and `logged`, which need the app.
            Update::Turn { .. } | Update::Logged { .. } | Update::Queue(..) => {}
            Update::BotsChanged => {
                if let Some(server) = &self.server {
                    server.list_bots();
                }
            }
        }
        false
    }
}

fn main() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // Two heaps, not one per thread: each keeps what it freed, so memory grew
    // with every reply read aloud. One made the threads wait on each other.
    // SAFETY: first in `main`, before any other thread.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    if log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    // `--orb-png <dir>`: the orb's reference frames as PNGs, for setting the
    // port beside the Mac's captures. No window, no server.
    let args: Vec<String> = std::env::args().collect();
    // Answers with no display, so the release can check the binary it ships runs.
    if args.iter().any(|a| a == "--version") {
        return println!("dray-island {}", env!("CARGO_PKG_VERSION"));
    }
    if let Some(dir) = args.iter().position(|a| a == "--orb-png").and_then(|i| args.get(i + 1)) {
        return orb::write_references(std::path::Path::new(dir)).expect("orb frames written");
    }
    // `--orb-csv <uniforms.csv> <size> <scale> <dir>`: the Mac reference's rows.
    if let Some(i) = args.iter().position(|a| a == "--orb-csv")
        && let [csv, size, scale, dir] = &args[i + 1..(i + 5).min(args.len())]
    {
        let (size, scale) = (size.parse().expect("a size in points"), scale.parse().expect("a scale"));
        return orb::write_from_csv(std::path::Path::new(csv), size, scale, std::path::Path::new(dir)).expect("orb frames written");
    }
    let (tx, mut rx) = mpsc::unbounded::<Msg>();
    // Dray holds our stdin open for its life, so EOF is Dray gone however it
    // went — quit, crash or kill. Run by hand, the flag is left off.
    // Dray's lines on the same pipe: `done <session id>` for a finished
    // session, `waiting <json>` for a bot's waiting notice, `prefs` after its
    // Settings wrote one.
    if std::env::args().any(|a| a == "--child") {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                let Ok(line) = line else { break };
                let msg = match line.trim().split_once(' ') {
                    Some(("done", id)) => Msg::Done { id: id.trim().to_string(), note: None, rows: Vec::new() },
                    Some(("waiting", json)) => match serde_json::from_str::<Waiting>(json) {
                        Ok(w) => Msg::Done { id: w.id, note: Some(w.note), rows: w.rows },
                        Err(err) => {
                            eprintln!("[island] unreadable waiting line: {err}");
                            continue;
                        }
                    },
                    _ if line.trim() == "prefs" => Msg::Prefs,
                    _ if line.trim() == "labs" => Msg::Labs,
                    _ => continue,
                };
                let _ = tx.unbounded_send(msg);
            }
            let _ = tx.unbounded_send(Msg::Quit);
        });
    }
    let (taps, shots, shift, keys_tx, voice_tx) = (tx.clone(), tx.clone(), tx.clone(), tx.clone(), tx.clone());
    sys::watch_taps(
        move |edge| {
            let _ = taps.unbounded_send(Msg::Key(edge));
        },
        move || {
            let _ = shots.unbounded_send(Msg::Capture);
        },
        move |armed| {
            let _ = shift.unbounded_send(Msg::Shift(armed));
        },
    );
    let server = server::run(move |update| {
        let _ = tx.unbounded_send(Msg::Server(update));
    });

    // Off a Mac GPUI quits once its last window closes, and the panel's
    // window goes on every close.
    gpui_platform::application().with_quit_mode(QuitMode::Explicit).run(move |cx: &mut App| {
        input::bind_keys(cx);
        let draft = Draft::new(cx);
        let island = cx.new(|_| Island {
            placement: prefs::read().placement,
            mode: prefs::read().mode,
            transcript: prefs::read().transcript,
            server: Some(server),
            draft: Some(draft),
            tx: Some(keys_tx),
            labs: Labs::read(),
            voice: Some(voice::Voice::new(move |e| {
                let _ = voice_tx.unbounded_send(Msg::Voice(e));
            })),
            ..Default::default()
        });
        cx.spawn(async move |cx| {
            while let Some(msg) = rx.next().await {
                cx.update(|cx| match msg {
                    Msg::Key(edge) => key_edge(&island, edge, cx),
                    Msg::Voice(event) => voice_event(&island, event, cx),
                    Msg::Labs => labs_changed(&island, cx),
                    Msg::Server(Update::Turn { session_id, turn }) => heard(&island, session_id, turn, cx),
                    Msg::Server(Update::Logged { session_id, event }) => logged(&island, session_id, event, cx),
                    Msg::Server(Update::Queue(session_id, held)) => queue_changed(&island, session_id, held, cx),
                    Msg::Capture => start_capture(&island, cx),
                    Msg::Shift(armed) => set_armed(&island, armed, cx),
                    Msg::Server(update) => {
                        let had_cards = !island.read(cx).asks.attention().is_empty();
                        let fresh = island.update(cx, |island, _| island.apply(update));
                        asks_changed(&island, fresh, had_cards, cx);
                    }
                    Msg::Done { id, note, rows } => finished(&island, id, note, rows, 0, false, cx),
                    Msg::Prefs => prefs_changed(&island, cx),
                    Msg::DoneKey(key) => done_key(&island, key, cx),
                    Msg::Quit => {
                        sound::forget();
                        // Throws away what is being said, as quitting the Mac's does.
                        if island.read(cx).draft().dictation != orb::Dictation::Idle
                            && let Some(server) = &island.read(cx).server
                        {
                            let _ = server.call("cancel_transcription", json!({}));
                        }
                        cx.quit();
                    }
                });
            }
        })
        .detach();
    });
}

/// After the asks moved: news is announced on a shut panel, the last card
/// answered elsewhere closes the panel it was on, and the pill and card follow.
fn asks_changed(island: &Entity<Island>, fresh: bool, had_cards: bool, cx: &mut App) {
    let (open, empty, flashing) = {
        let i = island.read(cx);
        (i.window.is_some(), i.asks.attention().is_empty(), i.flash.is_some())
    };
    if fresh && !open {
        announce(island, cx);
    }
    if fresh {
        cover_done(island, cx);
    }
    // Answered elsewhere with the panel shut: the done pill is back in view,
    // its clock with it.
    if empty && had_cards && !open {
        island.update(cx, |island, _| island.unseen_done.clear());
        if !island.read(cx).done.is_empty() {
            start_done_clock(island, cx);
        }
    }
    // Not while the reader is busy in the draft — dictating, or writing: a
    // card answered elsewhere leaves them to it, as on the Mac.
    if empty && had_cards && open && !flashing && !island.read(cx).draft().busy(cx) {
        close(island, cx);
    }
    island.update(cx, |island, cx| {
        if island.asks.attention().len() < 2 {
            island.listed = false;
        }
        cx.notify();
    });
    sync_card(island, cx);
    sync_pill(island, cx);
}

/// News reaching a shut panel: the pill's edge lit for a moment, and the
/// chime unless Dray's own window is in front, which sounds its own.
fn announce(island: &Entity<Island>, cx: &mut App) {
    if !sys::dray_in_front() {
        sound::chime();
    }
    let clock = island.update(cx, |island, cx| {
        island.glowing = true;
        island.glow_clock += 1;
        cx.notify();
        island.glow_clock
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(GLOW).await;
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                if island.glow_clock == clock {
                    island.glowing = false;
                    cx.notify();
                }
            })
        });
    })
    .detach();
}

/// Resets the card's state when the card on screen is a different ask.
fn sync_card(island: &Entity<Island>, cx: &mut App) {
    let Some((_, ask)) = island.read(cx).current() else { return };
    if island.read(cx).card.ask_id == ask.id {
        return;
    }
    let count = match &ask.kind {
        AskKind::Questions(qs) => qs.len(),
        AskKind::Permission(_) => 0,
    };
    let inputs = (0..count).map(|_| cx.new(|cx| TextInput::new("Something else…", cx))).collect();
    island.update(cx, |island, cx| {
        island.card = Card { ask_id: ask.id, picks: vec![Vec::new(); count], inputs, ..Default::default() };
        cx.notify();
    });
}

/// The pill is up while cards wait and the panel is shut.
fn sync_pill(island: &Entity<Island>, cx: &mut App) {
    let (want, has, placement) = {
        let i = island.read(cx);
        let news = !i.asks.attention().is_empty() || !i.done.is_empty();
        (i.window.is_none() && news && i.shot.is_none(), i.pill.is_some(), i.placement)
    };
    sync_done_keys(island, cx);
    if want && !has {
        let glass = sys::compositing();
        island.update(cx, |island, _| island.glass = glass);
        let bounds = place(placement, PILL.0, PILL.1, glass, cx);
        let state = island.clone();
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                // Drawn, never focused: a pill must not take the keys from
                // the app being typed in.
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: background(glass),
                app_id: Some("dray-island".into()),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&state, |_, _, cx| cx.notify()).detach();
                    Pill { island: state, emerge: None }
                })
            },
        );
        if let Ok(pill) = opened {
            let xid = wid_of(&pill, false, cx);
            island.update(cx, |island, _| {
                island.pill = Some(pill);
                island.pill_wid = xid;
            });
        }
    } else if !want && has {
        let pill = island.update(cx, |island, _| {
            island.pill_hovered = false;
            island.done_hovered = false;
            island.pill_wid = None;
            island.pill.take()
        });
        if let Some(pill) = pill {
            let _ = pill.update(cx, |_, window, _| window.remove_window());
        }
    }
}

/// The pointer on the pill: the cards open once it has rested there.
pub fn pill_hovered(island: &Entity<Island>, hovered: bool, cx: &mut App) {
    let clock = island.update(cx, |island, _| {
        island.pill_hovered = hovered;
        island.hover_clock += 1;
        island.hover_clock
    });
    if !hovered {
        return;
    }
    let island = island.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(DWELL).await;
        cx.update(|cx| {
            let i = island.read(cx);
            if i.pill_hovered && i.hover_clock == clock && i.window.is_none() {
                open_cards(&island, cx);
            }
        });
    })
    .detach();
}

/// A tap opens the panel, and one on an open panel closes it — until
/// dictation lands (stage 4), when that second tap starts listening instead.
/// The reader's tap: it opens the panel, and on an open panel starts or
/// stops dictating, so a double tap opens it listening. Under Sent the panel
/// is on its way out, so a tap keeps it open rather than dictating.
fn toggle(island: &Entity<Island>, cx: &mut App) {
    let (shown, asking, flashing) = {
        let i = island.read(cx);
        (i.window.is_some(), i.asking_app, i.flash.is_some())
    };
    if shown && flashing {
        island.update(cx, |island, cx| {
            island.flash = None;
            island.flash_clock += 1;
            cx.notify();
        });
    } else if shown {
        toggle_dictation(island, cx);
    } else if asking {
        // The panel is on its way up, so this is the tap that dictates.
        island.update(cx, |island, _| island.dictate_on_open = !island.dictate_on_open);
    } else {
        open(island, cx);
    }
}

pub fn toggle_dictation(island: &Entity<Island>, cx: &mut App) {
    match island.read(cx).draft().dictation {
        orb::Dictation::Recording => stop_dictation(island, false, cx),
        orb::Dictation::Idle => start_dictation(island, cx),
        _ => {}
    }
}


fn call(island: &Entity<Island>, cmd: &str, args: serde_json::Value, cx: &App) -> Option<futures::channel::oneshot::Receiver<server::Reply>> {
    island.read(cx).server.as_ref().map(|s| s.call(cmd, args))
}

/// Through the server to Dray's own recorder and model: one place sets up
/// dictation — model, microphone, mute — and the server forwards these to the
/// app over `host_call`. A server with no app answers "Open Dray to dictate".
pub fn start_dictation(island: &Entity<Island>, cx: &mut App) {
    let d = island.read(cx).draft();
    if d.dictation != orb::Dictation::Idle || d.start_pending {
        return;
    }
    let Some(reply) = call(island, "start_transcription", json!({}), cx) else { return };
    let run = island.update(cx, |island, cx| {
        island.notice = None;
        // The pill opened the panel on its cards; dictating is the reader
        // turning to the draft, so the orb and its clock must show.
        island.cards_first = false;
        let d = island.draft_mut();
        d.run += 1;
        d.start_pending = true;
        d.dictation = orb::Dictation::Starting;
        d.list_shown = false;
        d.menu = None;
        // The box leaves the panel while listening — gone in compact, hidden
        // in expanded — so its keys go to the panel, where ⏎ and Ctrl+Esc are
        // read; the box takes them back once the words land.
        d.want_focus = Some(Field::Panel);
        cx.notify();
        d.run
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = wait(reply, cx).await;
        cx.update(|cx| {
            island.update(cx, |island, _| island.draft_mut().start_pending = false);
            // Cancelled while it opened: a start that took is closed again.
            // `start_pending` kept any newer start from going out until now,
            // so this cancel can only close this run's own recording.
            let d = island.read(cx).draft();
            if d.run != run || d.dictation != orb::Dictation::Starting {
                if matches!(answer, Ok(serde_json::Value::Null)) {
                    let _ = call(&island, "cancel_transcription", json!({}), cx);
                }
                return;
            }
            let refusal = match &answer {
                Ok(serde_json::Value::Null) => None,
                Ok(v) => Some(match v.get("kind").and_then(|k| k.as_str()) {
                    Some("needsModel") => NEEDS_MODEL.to_string(),
                    _ => "Dray needs the microphone.".to_string(),
                }),
                Err(why) => Some(why.clone()),
            };
            match refusal {
                Some(why) => island.update(cx, |island, cx| {
                    let d = island.draft_mut();
                    d.dictation = orb::Dictation::Idle;
                    d.want_focus = Some(Field::Typing);
                    island.notice = Some(why);
                    cx.notify();
                }),
                None => {
                    island.update(cx, |island, cx| {
                        let d = island.draft_mut();
                        d.dictation = orb::Dictation::Recording;
                        d.recording_since = Some(std::time::Instant::now());
                        cx.notify();
                    });
                    sound::dictation_started();
                    poll_level(&island, cx);
                    start_annotation(&island, cx);
                }
            }
        });
    })
    .detach();
}

/// The microphone's level, polled rather than pushed, as the app's own
/// composer reads it: a missed reading is a dropped frame.
fn poll_level(island: &Entity<Island>, cx: &mut App) {
    let island = island.clone();
    cx.spawn(async move |cx| {
        loop {
            let reply = cx.update(|cx| {
                (island.read(cx).draft().dictation == orb::Dictation::Recording)
                    .then(|| call(&island, "transcription_level", json!({}), cx))
                    .flatten()
            });
            let Some(reply) = reply else { break };
            let peak = wait(reply, cx).await.ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            cx.update(|cx| island.update(cx, |island, _| island.draft_mut().peak = peak));
            cx.background_executor().timer(Duration::from_millis(50)).await;
        }
        cx.update(|cx| island.update(cx, |island, _| island.draft_mut().peak = 0.0));
    })
    .detach();
}

/// Stops and transcribes; the words become a row. `then_send` is a send that
/// waited on the words still being said, and goes once they have landed.
pub fn stop_dictation(island: &Entity<Island>, then_send: bool, cx: &mut App) {
    if island.read(cx).draft().dictation != orb::Dictation::Recording {
        return;
    }
    // A send waiting on the words goes where the reader pressed ⏎ with what
    // was there then, whatever they pick or write while the model works.
    if then_send && !pin(island, true, cx) {
        return;
    }
    transcribe(island, "stop_transcription", json!({}), then_send, cx);
}

/// Holds the send as it stands at ⏎ in the draft until what it waits on has
/// landed. The box's text joins it as a row of its own, and the box empties:
/// what is typed next is not this message's. A send already waiting for the
/// same task takes the new rows in; one waiting for another refuses, as one
/// pin is all there is and the rows must not go to the wrong task.
fn pin(island: &Entity<Island>, awaiting_words: bool, cx: &mut App) -> bool {
    let clash = island.read(cx).draft().pinned.as_ref().is_some_and(|p| p.target != island.read(cx).draft().target);
    if clash {
        island.update(cx, |island, cx| {
            island.notice = Some("The last message is still waiting on its screenshot.".into());
            cx.notify();
        });
        return false;
    }
    let typing = island.read(cx).draft().typing.clone();
    let text = typing.read(cx).text().trim().to_string();
    if !text.is_empty() {
        island.update(cx, |island, cx| island.draft_mut().add_row(&text, cx));
        typing.update(cx, |t, cx| t.clear(cx));
    }
    island.update(cx, |island, cx| {
        let d = island.draft_mut();
        let rows: Vec<u64> = d.rows.iter().map(|r| r.id).collect();
        let (target, picked_at) = (d.target.clone(), d.target_picks);
        let quiet = std::mem::take(&mut island.quiet_next);
        let d = island.draft_mut();
        let p = d.pinned.get_or_insert(Pinned { target, rows: Vec::new(), awaiting_words: false, picked_at, quiet });
        let fresh: Vec<u64> = rows.into_iter().filter(|id| !p.rows.contains(id)).collect();
        p.rows.extend(fresh);
        p.awaiting_words |= awaiting_words;
        cx.notify();
    });
    true
}

/// Whether any of `ids` is a screenshot or moment still landing.
fn landing(d: &Draft, ids: &[u64]) -> bool {
    d.rows.iter().any(|r| r.pending && ids.contains(&r.id))
}

/// Something a waiting send held for has landed: it goes once its words
/// are in and no screenshot or moment is still landing.
fn release_send(island: &Entity<Island>, cx: &mut App) {
    let d = island.read(cx).draft();
    // One request at a time: a send still running releases this one when done.
    if d.sending || d.pinned.as_ref().is_none_or(|p| p.awaiting_words || landing(d, &p.rows)) {
        return;
    }
    if let Some(pinned) = island.update(cx, |island, _| island.draft_mut().pinned.take()) {
        send_to_target(island, Some(pinned), cx);
    }
}

/// Runs the model again over the recording a failed run kept, so the words
/// need not be said twice.
pub fn retry_dictation(island: &Entity<Island>, cx: &mut App) {
    let Some(path) = island.read(cx).draft().retry_path.clone() else { return };
    if island.read(cx).draft().dictation != orb::Dictation::Idle {
        return;
    }
    transcribe(island, "retry_transcription", json!({ "path": path }), false, cx);
}

/// How long the model may take over a long recording.
const TRANSCRIBE_WITHIN: Duration = Duration::from_secs(180);

fn transcribe(island: &Entity<Island>, cmd: &str, args: serde_json::Value, then_send: bool, cx: &mut App) {
    let Some(reply) = call(island, cmd, args, cx) else { return };
    // The microphone closes, and the screen with it: a moment still being
    // drawn is taken first.
    end_annotation(island, cx);
    let run = island.update(cx, |island, cx| {
        island.notice = None;
        let d = island.draft_mut();
        // A retry is a run of its own; a stop finishes the run it stops.
        if d.dictation == orb::Dictation::Idle {
            d.run += 1;
        }
        d.dictation = orb::Dictation::Transcribing;
        d.recording_since = None;
        cx.notify();
        d.run
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        let timer = cx.background_executor().timer(TRANSCRIBE_WITHIN);
        let answer = match futures::future::select(reply, Box::pin(timer)).await {
            futures::future::Either::Left((answer, _)) => answer.unwrap_or_else(|_| Err("No answer from Dray.".into())),
            futures::future::Either::Right(_) => Err("Dray didn't answer in time.".into()),
        };
        cx.update(|cx| {
            // Thrown away meanwhile: its words, its state and its send are void.
            if island.read(cx).draft().run != run {
                return;
            }
            let (placed, row) = island.update(cx, |island, cx| {
                let placed = place_words(island, answer, cx);
                let d = island.draft_mut();
                d.dictation = orb::Dictation::Idle;
                d.want_focus = Some(Field::Typing);
                cx.notify();
                placed
            });
            if then_send {
                let quiet = island.read(cx).draft().pinned.as_ref().is_some_and(|p| p.quiet);
                // A failed run keeps the draft open, its notice and Retry
                // with it, so the send waits for the reader again.
                let empty = island.update(cx, |island, _| {
                    let d = island.draft_mut();
                    if !placed {
                        d.pinned = None;
                    } else if let Some(p) = d.pinned.as_mut() {
                        p.rows.extend(row);
                        p.awaiting_words = false;
                    }
                    d.pinned.as_ref().is_some_and(|p| p.rows.is_empty())
                });
                if quiet && (!placed || empty) {
                    hold_said_nothing(&island, placed, cx);
                }
                release_send(&island, cx);
            }
        });
    })
    .detach();
}

/// Whether the model answered: words become a row, every other outcome a
/// notice, and a failure keeps its recording for Retry.
fn place_words(island: &mut Island, answer: server::Reply, cx: &mut App) -> (bool, Option<u64>) {
    let outcome = match answer {
        Ok(v) => v,
        // Nothing was read or deleted: whatever Retry held still stands.
        Err(why) => {
            island.notice = Some(why);
            return (false, None);
        }
    };
    let mut row = None;
    let value = outcome.get("value").cloned().unwrap_or_default();
    let (notice, ok) = match outcome.get("kind").and_then(|k| k.as_str()) {
        Some("text") => {
            let text = value.as_str().unwrap_or_default().trim().to_string();
            if !text.is_empty() {
                row = Some(island.draft_mut().add_said(&text, cx));
                sound::dictation_stopped();
            }
            (None, true)
        }
        Some("empty") => (Some("No words heard.".to_string()), true),
        Some("needsModel") => (Some(NEEDS_MODEL.to_string()), false),
        Some("noAudio") => (Some("Dray heard nothing. Check the microphone.".to_string()), false),
        _ => (Some(value.get("message").and_then(|m| m.as_str()).unwrap_or("Dictation failed.").to_string()), false),
    };
    island.notice = notice;
    let kept = value.get("audioPath").and_then(|p| p.as_str()).map(str::to_string);
    let d = island.draft_mut();
    if ok {
        d.retry_path = None;
    } else if kept.is_some() {
        d.retry_path = kept;
    }
    (ok, row)
}

/// Ctrl+Esc: throws away what is being said and puts the panel away, the
/// Mac's ⌘Esc.
pub fn cancel_dictation(island: &Entity<Island>, cx: &mut App) {
    throw_away(island, cx);
    close(island, cx);
}

/// Ends the current run unheard: the recorder is told, and any reply still
/// coming for it is ignored.
fn throw_away(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).draft().dictation == orb::Dictation::Idle {
        return;
    }
    end_annotation(island, cx);
    let _ = call(island, "cancel_transcription", json!({}), cx);
    island.update(cx, |island, cx| {
        let d = island.draft_mut();
        d.run += 1;
        d.thrown += 1;
        // A send waiting on these words is called off; its rows stay.
        d.pinned = None;
        d.dictation = orb::Dictation::Idle;
        d.recording_since = None;
        d.peak = 0.0;
        cx.notify();
    });
}

/// The reader's layout pick, kept and drawn at once.
pub fn set_mode(island: &Entity<Island>, mode: prefs::Mode, cx: &mut App) {
    prefs::set("mode", mode);
    island.update(cx, |island, cx| {
        island.mode = mode;
        island.menu = false;
        cx.notify();
    });
}

/// Shows or hides the transcript over the draft, kept for the next open.
pub fn set_transcript(island: &Entity<Island>, shown: bool, cx: &mut App) {
    prefs::set("transcript", if shown { "shown" } else { "hidden" });
    island.update(cx, |island, cx| {
        island.transcript = shown;
        island.menu = false;
        cx.notify();
    });
}

/// Whether what is on screen has to be told: the panel is up on this session.
fn on_screen(island: &Island, session_id: &str) -> bool {
    island.window.is_some() && island.transcript && island.draft().session() == Some(session_id)
}

/// One event of a session whose transcript is held.
fn logged(island: &Entity<Island>, session_id: String, event: transcript::Event, cx: &mut App) {
    island.update(cx, |island, cx| {
        // Delivered: it is the turn's now, and no longer waiting.
        if let transcript::What::Prompt { text, .. } = &event.what
            && let Some(held) = island.queued.get_mut(&session_id)
            && let Some(at) = held.iter().position(|q| q.text == *text)
        {
            held.remove(at);
            island.queued_rev += 1;
        }
        if let Some(held) = island.transcripts.get_mut(&session_id) {
            held.live(event);
        }
        if on_screen(island, &session_id) {
            cx.notify();
        }
    });
}

fn queue_changed(island: &Entity<Island>, session_id: String, held: Vec<transcript::Queued>, cx: &mut App) {
    island.update(cx, |island, cx| {
        if held.is_empty() {
            island.queued.remove(&session_id);
        } else {
            island.queued.insert(session_id.clone(), held);
        }
        island.queued_rev += 1;
        if on_screen(island, &session_id) {
            cx.notify();
        }
    });
}

/// The transcript drawn has not been read on this connection.
pub fn transcript_due(island: &Island, session_id: &str) -> bool {
    matches!(island.link, Link::Up) && island.transcripts.get(session_id).is_none_or(|h| h.read_on != Some(island.connection))
}

/// How much of a session the first read brings, and each older page.
const TURNS: u32 = 8;
const OLDER: u32 = 16;

/// A read of a session's log, as the desktop's `readAs` asks for one: a bot's
/// chat as the conversation alone.
fn read_log(island: &Entity<Island>, session_id: &str, cmd: &str, mut args: serde_json::Value, cx: &App) -> Option<futures::channel::oneshot::Receiver<server::Reply>> {
    args["sessionId"] = json!(session_id);
    if island.read(cx).bot(session_id).is_some() {
        args["bot"] = json!(true);
    }
    call(island, cmd, args, cx)
}

/// Joins an answer's events off the UI's thread: a long turn's are megabytes.
async fn read_page(reply: futures::channel::oneshot::Receiver<server::Reply>, cx: &mut gpui::AsyncApp) -> Result<Option<transcript::Page>, String> {
    let answer = wait(reply, cx).await?;
    Ok(cx.background_executor().spawn(async move { transcript::page(&answer) }).await)
}

/// Reads a session's newest turns and follows it from here on, laying them
/// over what is held.
pub fn load_transcript(island: &Entity<Island>, session_id: String, cx: &mut App) {
    if island.read(cx).transcripts.get(&session_id).is_some_and(|h| h.reading.is_some()) {
        return;
    }
    // Followed first, so nothing logged while the read is out is missed.
    if let Some(server) = &island.read(cx).server {
        server.follow(&session_id);
    }
    let Some(reply) = read_log(island, &session_id, "get_session_by_id", json!({ "turns": TURNS }), cx) else { return };
    let read_on = island.update(cx, |island, _| {
        let held = island.transcripts.entry(session_id.clone()).or_default();
        held.reading = Some(Default::default());
        held.read_on = Some(island.connection);
        island.connection
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = read_page(reply, cx).await;
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                // Dropped while the read was out, or dropped and read again.
                let Some(held) = island.transcripts.get_mut(&session_id).filter(|h| h.reading.is_some() && h.read_on == Some(read_on)) else {
                    return;
                };
                match answer {
                    Ok(Some(page)) => held.read(page),
                    other => {
                        held.reading = None;
                        held.error = Some(other.err().unwrap_or_else(|| "Session not found.".into()));
                    }
                }
                cx.notify();
            })
        });
    })
    .detach();
}

/// Reads the page above what is held; `done` runs once it has landed or failed.
pub fn load_older(island: &Entity<Island>, session_id: String, cx: &mut App, done: impl FnOnce(&mut App) + 'static) {
    let before = island.read(cx).transcripts.get(&session_id).filter(|h| !h.paging).and_then(|h| h.older);
    let Some(before) = before else { return };
    let Some(reply) = read_log(island, &session_id, "get_session_page", json!({ "before": before, "turns": OLDER }), cx) else { return };
    island.update(cx, |island, cx| {
        if let Some(held) = island.transcripts.get_mut(&session_id) {
            held.paging = true;
        }
        cx.notify();
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = read_page(reply, cx).await.ok().flatten();
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                if let Some(held) = island.transcripts.get_mut(&session_id) {
                    held.paging = false;
                    if let Some(page) = answer.filter(|_| held.older == Some(before)) {
                        held.put_older(page);
                    }
                }
                cx.notify();
            });
            done(cx);
        });
    })
    .detach();
}

/// The pill: the panel, on the cards, whatever the draft holds.
pub fn open_cards(island: &Entity<Island>, cx: &mut App) {
    island.update(cx, |island, _| island.cards_first = true);
    open(island, cx);
}

/// A tap over Dray's window opens on the session that window has open, asked
/// before the panel shows so the title never flips under the reader. The app
/// answers nothing unless its window has focus, so every open asks, and gives
/// up after half a second.
pub fn open(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).asking_app || island.read(cx).window.is_some() {
        return;
    }
    let Some(reply) = island.read(cx).server.as_ref().map(|s| s.call("selected_session", json!({}))) else { return };
    island.update(cx, |island, _| island.asking_app = true);
    let island = island.clone();
    cx.spawn(async move |cx| {
        let timer = cx.background_executor().timer(Duration::from_millis(500));
        let picked = match futures::future::select(reply, Box::pin(timer)).await {
            futures::future::Either::Left((Ok(Ok(serde_json::Value::String(id))), _)) => Some(id),
            _ => None,
        };
        cx.update(|cx| {
            island.update(cx, |island, _| island.asking_app = false);
            if let Some(id) = picked.filter(|id| island.read(cx).session(id).is_some()) {
                pick_target(&island, Target::Session(id), cx);
            }
            show(&island, cx);
            if island.update(cx, |island, _| std::mem::take(&mut island.dictate_on_open)) {
                start_dictation(&island, cx);
            }
        });
    })
    .detach();
}

/// With nothing picked, or a pick gone from the index: the session last
/// used, else the newest, else a new task.
fn settle_target(island: &Entity<Island>, cx: &mut App) {
    // A project attached in Dray while the draft sat on a new task would
    // otherwise never reach the bar: its lists are read again at each open.
    if island.read(cx).draft().target == Some(Target::New) {
        return load_picks(island, cx);
    }
    let target = {
        let i = island.read(cx);
        let ok = match &i.draft().target {
            Some(Target::Session(id)) => i.session(id).is_some(),
            Some(Target::New) | None => false,
        };
        if ok {
            return;
        }
        let listed = i.listed(cx);
        let last: Option<String> = prefs::get("lastSession");
        listed
            .iter()
            .find(|s| Some(&s.session_id) == last.as_ref())
            .or(listed.first())
            .map(|s| Target::Session(s.session_id.clone()))
            .unwrap_or(Target::New)
    };
    pick_target(island, target, cx);
}

fn show(island: &Entity<Island>, cx: &mut App) {
    show_as(island, true, cx);
}

/// `keyed` false leaves the keys with the app beneath: a held key's visit
/// talks, and a reply read aloud lands while the reader works elsewhere.
fn show_as(island: &Entity<Island>, keyed: bool, cx: &mut App) {
    if island.read(cx).window.is_some() {
        return;
    }
    island.update(cx, |island, _| {
        island.holding = false;
        island.voice_opened = false;
    });
    // The panel covers the done pill: what it already showed is spent. Not
    // on coming back from a screenshot, which covered nothing new.
    if !island.update(cx, |island, _| std::mem::take(&mut island.stepped_aside)) {
        cover_done(island, cx);
    }
    if let Some(server) = &island.read(cx).server {
        server.relist();
        // Counted by the server off this connection; nothing rides but the name.
        let _ = server.call("island_opened", json!({}));
    }
    settle_target(island, cx);
    // Read here, not on each frame: it names the key, which Dray's Settings can move.
    island.update(cx, |island, _| island.draft_mut().prompt = draft::placeholder());
    sync_card(island, cx);
    let glass = sys::compositing();
    island.update(cx, |island, _| island.glass = glass);
    let placement = island.read(cx).placement;
    let bounds = place(placement, panel_width(glass), HEIGHT, glass, cx);
    let state = island.clone();
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            // Override-redirect on X11: the window manager neither frames,
            // moves nor focuses it, and it sits over every managed window.
            // A topmost tool window on Windows, off the taskbar and Alt+Tab.
            kind: WindowKind::PopUp,
            focus: keyed,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: background(glass),
            app_id: Some("dray-island".into()),
            ..Default::default()
        },
        move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|cx| {
                cx.observe(&state, |_, _, cx| cx.notify()).detach();
                Panel::new(state, focus)
            })
        },
    );
    let Ok(handle) = opened else {
        eprintln!("island: could not open the panel");
        return;
    };
    let ours = wid_of(&handle, keyed, cx);
    let focus = if keyed { ours.and_then(|ours| Some((ours, sys::take_focus(ours)?))) } else { None };
    island.update(cx, |island, cx| {
        island.window = Some(handle);
        island.wid = ours;
        island.focus = focus;
        island.keyed = keyed;
        island.menu = false;
        let field = if island.card_up(cx).is_some() { Field::Panel } else { Field::Typing };
        island.draft_mut().want_focus = Some(field);
        cx.notify();
    });
    sync_pill(island, cx);
}

pub fn close(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).draft().listening() {
        throw_away(island, cx);
    }
    let (window, focus) = island.update(cx, |island, cx| {
        // The text box's focus goes with the window, so it reopens as the
        // button showing what was typed; a click takes the keyboard back.
        island.card.editing = false;
        // A window going away under the pointer never hears it leave.
        island.camera_hovered = false;
        island.orb_hovered = false;
        island.listed = false;
        island.flash = None;
        island.notice = None;
        island.ask_tab = None;
        island.wid = None;
        island.cards_first = false;
        island.voice_opened = false;
        island.keyed = false;
        let draft = island.draft_mut();
        draft.list_shown = false;
        draft.menu = None;
        cx.notify();
        (island.window.take(), island.focus.take())
    });
    // Before the window goes, while the panel can still be asked whether it
    // holds the keyboard.
    if let Some((ours, before)) = focus {
        sys::give_back(ours, before);
    }
    if let Some(window) = window {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    // The picked session's stays, or every open would read it again and the
    // panel grow under the reader.
    island.update(cx, |island, _| {
        let kept = island.draft().session().map(str::to_string);
        island.transcripts.retain(|id, _| Some(id) == kept.as_ref());
        island.transcripts.shrink_to_fit();
        if let Some(server) = &island.server {
            server.unfollow(|id| Some(id) == kept.as_deref());
        }
    });
    released_done(island, cx);
    sync_pill(island, cx);
}

/// Device pixels per GPUI pixel: the work area is in the former, bounds in the latter.
fn scale(cx: &App) -> f32 {
    let Some(display) = cx.primary_display() else { return 1. };
    sys::screen_width().map_or(1., |w| w as f32 / display.bounds().size.width.as_f32())
}

fn background(glass: bool) -> WindowBackgroundAppearance {
    if glass { WindowBackgroundAppearance::Transparent } else { WindowBackgroundAppearance::Opaque }
}

/// The panel window's width: the card, and the room beside it when clear.
fn panel_width(glass: bool) -> f32 {
    if glass { WIDTH + 2. * ROOM } else { WIDTH }
}

/// Centred on the primary display, against the work area's top or bottom so
/// a panel bar or dock that reserves an edge is never covered. At the top it
/// hangs flush from the bar, as the Mac's hangs from the notch.
fn place(placement: Placement, width: f32, height: f32, glass: bool, cx: &App) -> Bounds<Pixels> {
    let size = size(px(width), px(height));
    let Some(display) = cx.primary_display() else {
        return Bounds::centered(None, size, cx);
    };
    let screen = display.bounds();
    let scale = scale(cx);
    let (top, bottom) = match sys::work_area() {
        Some((_, y, _, h)) => (
            px(y as f32 / scale).max(screen.top()),
            px((y + h) as f32 / scale).min(screen.bottom()),
        ),
        None => (screen.top(), screen.bottom()),
    };
    let x = screen.center().x - px(width / 2.);
    let y = match placement {
        Placement::Top => top,
        // A clear window stands off by its own shadow room.
        Placement::Bottom => bottom - px(height + if glass { 0. } else { GAP }),
    };
    Bounds::new(gpui::point(x, y), size)
}

/// Fits the open panel, or the pill, to what it draws, keeping it against
/// its edge: at the bottom it grows upward.
pub fn fit(island: &Entity<Island>, pill: bool, width: f32, height: f32, cx: &mut App) {
    let (xid, placement, glass) = {
        let i = island.read(cx);
        (if pill { i.pill_wid } else { i.wid }, i.placement, i.glass)
    };
    let Some(xid) = xid else { return };
    let height = height.min(work_height(cx));
    let bounds = place(placement, width, height, glass, cx);
    let s = scale(cx);
    let at = |p: Pixels| (p.as_f32() * s).round() as i32;
    sys::configure(xid, at(bounds.origin.x), at(bounds.origin.y), at(bounds.size.width), at(bounds.size.height));
}

/// The work area's height in GPUI pixels, which a window never outgrows.
pub fn work_height(cx: &App) -> f32 {
    let screen = cx.primary_display().map(|d| d.bounds().size.height.as_f32()).unwrap_or(f32::MAX);
    sys::work_area().map_or(screen, |(_, _, _, h)| (h as f32 / scale(cx)).min(screen))
}

/// Moves an open panel to the reader's pick, and keeps the pick.
pub fn set_placement(island: &Entity<Island>, placement: Placement, cx: &mut App) {
    prefs::set_placement(placement);
    island.update(cx, |island, _| island.placement = placement);
    // GPUI has no move for a window it made, so the panel is made again there.
    close(island, cx);
    open(island, cx);
}

/// Puts one session's cards away unanswered, or every session's with none
/// named. They still wait in Dray, and the next new ask brings them back.
pub fn dismiss(island: &Entity<Island>, session_id: Option<String>, cx: &mut App) {
    let empty = island.update(cx, |island, cx| {
        island.asks.dismiss(session_id.as_deref());
        if session_id.is_none() || island.ask_tab == session_id {
            island.ask_tab = None;
        }
        island.listed = false;
        cx.notify();
        island.asks.attention().is_empty()
    });
    if empty {
        close(island, cx);
    }
    sync_card(island, cx);
    sync_pill(island, cx);
}

/// Picks a session's card from the list.
pub fn pick(island: &Entity<Island>, session_id: String, cx: &mut App) {
    island.update(cx, |island, cx| {
        island.ask_tab = Some(session_id);
        island.listed = false;
        cx.notify();
    });
    sync_card(island, cx);
}

/// Opens a session in Dray's window and puts the panel away.
pub fn show_in_app(island: &Entity<Island>, session_id: String, cx: &mut App) {
    let Some(reply) = island.read(cx).server.as_ref().map(|s| s.call("show_session", json!({ "sessionId": session_id })))
    else {
        return;
    };
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = wait(reply, cx).await;
        cx.update(|cx| match answer {
            Ok(_) => close(&island, cx),
            Err(why) => island.update(cx, |island, cx| {
                island.notice = Some(why);
                cx.notify();
            }),
        });
    })
    .detach();
}

/// Answers the card on screen with a permission option.
pub fn respond(island: &Entity<Island>, option_id: String, cx: &mut App) {
    let Some((key, ask)) = island.read(cx).current() else { return };
    let AskKind::Permission(p) = &ask.kind else { return };
    let Some(option) = p.options.iter().find(|o| o.id == option_id) else { return };
    let label = asks::answered_label(option);
    let args = json!({ "sessionId": key, "requestId": ask.request_id, "optionId": option_id });
    send_answer(island, key, ask, "respond_permission", args, label, cx);
}

/// Answers the card on screen's questions with what was picked and typed.
pub fn answer(island: &Entity<Island>, cx: &mut App) {
    let Some((key, ask)) = island.read(cx).current() else { return };
    let AskKind::Questions(questions) = &ask.kind else { return };
    let (picks, typed) = {
        let card = &island.read(cx).card;
        (card.picks.clone(), card.inputs.iter().map(|i| i.read(cx).text().to_string()).collect::<Vec<_>>())
    };
    let answers = asks::answers(questions, &picks, &typed);
    let args = json!({ "sessionId": key, "requestId": ask.request_id, "answers": answers });
    send_answer(island, key, ask, "answer_questions", args, "Sent", cx);
}

/// How long a call may go unanswered before the reader is told: a server
/// stopped with its socket still open would otherwise hold a send forever.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// A call's answer, or the reason there is none.
async fn wait(reply: futures::channel::oneshot::Receiver<server::Reply>, cx: &mut gpui::AsyncApp) -> server::Reply {
    let timer = cx.background_executor().timer(ANSWER_WITHIN);
    match futures::future::select(reply, Box::pin(timer)).await {
        futures::future::Either::Left((answer, _)) => answer.unwrap_or_else(|_| Err("No answer from Dray.".into())),
        futures::future::Either::Right(_) => Err("Dray didn't answer in time.".into()),
    }
}

/// Says what was done and starts its clock; `after_flash` with the same
/// clock closes on it, or turns to a card still waiting.
fn start_flash(island: &mut Island, label: &'static str) -> u64 {
    sound::send();
    quiet_flash(island, label)
}

/// `start_flash` without its sound, for what was kept and not sent.
fn quiet_flash(island: &mut Island, label: &'static str) -> u64 {
    island.flash = Some(label);
    island.flash_clock += 1;
    island.flash_clock
}

async fn after_flash(island: &Entity<Island>, clock: u64, cx: &mut gpui::AsyncApp) {
    cx.background_executor().timer(FLASH).await;
    cx.update(|cx| {
        let (flashing, empty) = {
            let i = island.read(cx);
            (i.flash.is_some() && i.flash_clock == clock, i.asks.attention().is_empty())
        };
        // A waiting send can go while the reader dictates or writes the
        // next one; closing then would throw that away.
        let busy = island.read(cx).draft().busy(cx);
        if flashing && empty && !busy {
            close(island, cx);
        } else if flashing {
            island.update(cx, |island, cx| {
                island.flash = None;
                cx.notify();
            });
        }
    });
}

/// Sends an answer. The last card says what was done, then the panel
/// closes; an answer that did not land leaves the card, with the reason.
fn send_answer(
    island: &Entity<Island>,
    key: String,
    ask: Ask,
    cmd: &str,
    args: serde_json::Value,
    label: &'static str,
    cx: &mut App,
) {
    let reply = island.update(cx, |island, cx| {
        if island.card.busy || island.server.is_none() {
            return None;
        }
        let last = island.asks.attention() == [key.clone()] && island.asks.waiting(&key).len() == 1;
        island.card.busy = true;
        island.notice = None;
        let flash = last.then(|| start_flash(island, label));
        cx.notify();
        Some((island.server.as_ref()?.call(cmd, args), flash))
    });
    let Some((reply, flash)) = reply else { return };
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = wait(reply, cx).await;
        let landed = answer.is_ok();
        cx.update(|cx| {
            let had_cards = !island.read(cx).asks.attention().is_empty();
            island.update(cx, |island, cx| {
                island.card.busy = false;
                match answer {
                    // The server's own `permission_decided` follows; retiring
                    // it now keeps the card from lingering until it does.
                    Ok(_) => island.asks.decided(&key, &ask.request_id),
                    Err(why) => {
                        island.flash = None;
                        island.notice = Some(why);
                    }
                }
                cx.notify();
            });
            asks_changed(&island, false, had_cards, cx);
        });
        // Only an answer that drew the flash closes on it.
        let Some(clock) = flash.filter(|_| landed) else { return };
        after_flash(&island, clock, cx).await;
    })
    .detach();
}

/// Where the draft goes: a session, remembered as the last one used, or a
/// new task, whose lists are read fresh.
pub fn pick_target(island: &Entity<Island>, target: Target, cx: &mut App) {
    if let Target::Session(id) = &target {
        prefs::set("lastSession", id);
    }
    let new = target == Target::New;
    island.update(cx, |island, cx| {
        let draft = island.draft_mut();
        draft.target = Some(target);
        draft.target_picks += 1;
        draft.menu = None;
        if new {
            draft.list_shown = false;
        }
        cx.notify();
    });
    if new {
        load_picks(island, cx);
    }
}

/// ↑/↓ through the switcher; opening it, either lands on its top row.
pub fn move_list(island: &Entity<Island>, delta: isize, cx: &mut App) {
    let next = {
        let i = island.read(cx);
        let list = i.listed(cx);
        if list.is_empty() {
            None
        } else {
            let opening = !i.draft().list_shown;
            let at = (!opening).then(|| i.draft().session().and_then(|id| list.iter().position(|s| s.session_id == id))).flatten();
            let next = at.map_or(0, |at| at.saturating_add_signed(delta).min(list.len() - 1));
            let scroll = &i.draft().list_scroll;
            let at = scroll.offset();
            scroll.set_offset(gpui::point(at.x, px(panel::scroll_to_row(next, at.y.as_f32()))));
            Some(list[next].session_id.clone())
        }
    };
    island.update(cx, |island, cx| {
        island.draft_mut().list_shown = true;
        cx.notify();
    });
    if let Some(id) = next {
        pick_target(island, Target::Session(id), cx);
    }
}

/// Return in the switcher, or a click on a row: that session, then back to
/// the box. A search with no row picked takes its best match.
pub fn choose(island: &Entity<Island>, picked: Option<String>, cx: &mut App) {
    let target = picked.or_else(|| {
        let i = island.read(cx);
        let list = i.listed(cx);
        let held = i.draft().session().is_some_and(|id| list.iter().any(|s| s.session_id == id));
        (!held).then(|| list.first().map(|s| s.session_id.clone())).flatten()
    });
    if let Some(id) = target {
        pick_target(island, Target::Session(id), cx);
    }
    let search = island.read(cx).draft().search.clone();
    search.update(cx, |s, cx| s.clear(cx));
    island.update(cx, |island, cx| {
        let draft = island.draft_mut();
        draft.list_shown = false;
        draft.want_focus = Some(Field::Typing);
        cx.notify();
    });
}

/// Opens or closes the switcher; opened, the search takes the keys.
pub fn toggle_list(island: &Entity<Island>, cx: &mut App) {
    island.update(cx, |island, cx| {
        let draft = island.draft_mut();
        draft.list_shown = !draft.list_shown;
        draft.want_focus = Some(if draft.list_shown { Field::Search } else { Field::Typing });
        cx.notify();
    });
}

/// Ctrl+⏎: what is in the box becomes a row of the message.
pub fn add_typed(island: &Entity<Island>, cx: &mut App) {
    let typing = island.read(cx).draft().typing.clone();
    let text = typing.read(cx).text().trim().to_string();
    if text.is_empty() {
        return;
    }
    island.update(cx, |island, cx| {
        island.draft_mut().add_row(&text, cx);
        cx.notify();
    });
    typing.update(cx, |t, cx| t.clear(cx));
}

pub fn remove_row(island: &Entity<Island>, id: u64, cx: &mut App) {
    island.update(cx, |island, cx| {
        island.draft_mut().rows.retain(|r| r.id != id);
        cx.notify();
    });
}

/// Drops the row dragged where another sits, and that one makes room.
pub fn move_row(island: &Entity<Island>, id: u64, before: u64, cx: &mut App) {
    island.update(cx, |island, cx| {
        island.draft_mut().move_row(id, before);
        cx.notify();
    });
}

/// The composer's step-through chords, live only where the bar they drive is drawn.
#[derive(Clone, Copy)]
pub enum Step {
    Agent,
    Model,
    Effort,
    Worktree,
    Project,
}

pub fn step_pick(island: &Entity<Island>, step: Step, cx: &mut App) {
    if let Step::Project = step {
        if let Some(path) = island.read(cx).draft().picks.next_project() {
            pick_project(island, path, cx);
        }
        return;
    }
    island.update(cx, |island, cx| {
        let picks = &mut island.draft_mut().picks;
        match step {
            Step::Agent => picks.next_harness(),
            Step::Model => picks.next_model(),
            Step::Effort => picks.next_effort(),
            Step::Worktree => picks.toggle_worktree(),
            Step::Project => {}
        }
        cx.notify();
    });
    load_models(island, cx);
}

/// Every connected list a new task's bar reads, fresh on every new task:
/// projects get attached in Dray.
pub fn load_picks(island: &Entity<Island>, cx: &mut App) {
    let Some((projects, agents)) = island
        .read(cx)
        .server
        .as_ref()
        .map(|s| (s.call("list_projects", json!({})), s.call("agent_availability", json!({}))))
    else {
        return;
    };
    let island = island.clone();
    cx.spawn(async move |cx| {
        let (projects, agents) = futures::join!(projects, agents);
        let read = |r: Result<server::Reply, _>| r.ok().and_then(Result::ok);
        let (projects, agents) = (read(projects), read(agents));
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                let projects = projects.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
                let agents = agents.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
                island.draft_mut().picks.take(projects, agents);
                cx.notify();
            });
            load_models(&island, cx);
        });
    })
    .detach();
}

/// The picked agent's models, read once per run: a failure caches nothing.
pub fn load_models(island: &Entity<Island>, cx: &mut App) {
    let harness = island.read(cx).draft().picks.harness.clone();
    if island.read(cx).draft().picks.models.contains_key(&harness) {
        return;
    }
    let Some(reply) = island.read(cx).server.as_ref().map(|s| s.call("list_models", json!({ "harness": harness })))
    else {
        return;
    };
    let island = island.clone();
    cx.spawn(async move |cx| {
        let Ok(Ok(list)) = reply.await else { return };
        let Ok(list) = serde_json::from_value::<Vec<newtask::Model>>(list) else { return };
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                island.draft_mut().picks.models.insert(harness, list);
                cx.notify();
            })
        });
    })
    .detach();
}

/// Picks a project, stamped on the server as Dray's own pick is, so the next
/// new task in either lands on it.
pub fn pick_project(island: &Entity<Island>, path: String, cx: &mut App) {
    if let Some(server) = &island.read(cx).server {
        let _ = server.call("set_last_selected_project", json!({ "path": path }));
    }
    island.update(cx, |island, cx| {
        let draft = island.draft_mut();
        draft.picks.project = Some(path);
        draft.menu = None;
        draft.want_focus = Some(Field::Typing);
        cx.notify();
    });
}

/// Ctrl+S: the text becomes a draft in Dray's sidebar, a new task on the
/// bar's picks, or on the pinned session's own settings when one is up. Drafts
/// hold text alone, so one with a file in it is refused rather than half kept.
pub fn save_draft(island: &Entity<Island>, cx: &mut App) {
    let d = island.read(cx).draft();
    if d.dictation != orb::Dictation::Idle || d.sending || d.saving || d.rows.iter().any(|r| r.pending) {
        return;
    }
    let (typing_box, typing) = (d.typing.clone(), d.typing.read(cx).text().to_string());
    let (text, files) = draft::compose(&d.snapshot(None, cx), &typing);
    let Some(target) = d.target.clone().filter(|_| !text.is_empty()) else { return };
    let settings = if !files.is_empty() {
        Err("Drafts hold text only. Remove the images to save one.")
    } else {
        match &target {
            Target::Session(id) => match island.read(cx).session(id) {
                Some(s) => Ok(draft::Settings::of(s)),
                None => return,
            },
            Target::New => draft::Settings::picked(&d.picks).ok_or("Pick a project first."),
        }
    };
    let saved: Vec<u64> = d.rows.iter().map(|r| r.id).collect();
    let reply = match settings {
        Ok(s) => call(island, "create_draft", json!({ "draft": s.draft(&text) }), cx),
        Err(why) => {
            return island.update(cx, |island, cx| {
                island.notice = Some(why.into());
                cx.notify();
            });
        }
    };
    let Some(reply) = reply else { return };
    island.update(cx, |island, _| island.draft_mut().saving = true);
    let island = island.clone();
    cx.spawn(async move |cx| {
        let answer = wait(reply, cx).await;
        let clock = cx.update(|cx| {
            let clock = island.update(cx, |island, cx| {
                cx.notify();
                island.draft_mut().saving = false;
                if let Err(why) = answer {
                    island.notice = Some(why);
                    return None;
                }
                island.notice = None;
                island.draft_mut().rows.retain(|r| !saved.contains(&r.id));
                Some(quiet_flash(island, "Saved as draft"))
            });
            if clock.is_some() && typing_box.read(cx).text() == typing {
                typing_box.update(cx, |t, cx| t.clear(cx));
            }
            clock
        });
        if let Some(clock) = clock {
            after_flash(&island, clock, cx).await;
        }
    })
    .detach();
}

/// ⏎: the rows and the box as one prompt, to the session picked or as a new
/// task. Sent is said at once and the request runs behind it; a send that
/// fails comes back as the draft, with the reason.
pub fn send(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).draft().saving {
        return;
    }
    send_to_target(island, None, cx);
}

/// `send`, to `pinned` where a send waited on dictation, else to the task
/// picked now.
fn send_to_target(island: &Entity<Island>, pinned: Option<Pinned>, cx: &mut App) {
    // A pinned send's rows are fixed, so a recording started since is
    // neither its business nor stopped by it.
    if pinned.is_none() {
        match island.read(cx).draft().dictation {
            orb::Dictation::Recording => return stop_dictation(island, true, cx),
            orb::Dictation::Idle => {}
            _ => return,
        }
    }
    // This send's rows: a pinned one's own, else every row no waiting send
    // holds, so a second ⏎ sends what came after without waiting on the first.
    let own: Vec<u64> = match &pinned {
        Some(p) => p.rows.clone(),
        None => {
            let d = island.read(cx).draft();
            let waiting = d.pinned.as_ref().map(|p| p.rows.clone()).unwrap_or_default();
            d.rows.iter().map(|r| r.id).filter(|id| !waiting.contains(id)).collect()
        }
    };
    // A screenshot or moment still landing is part of this message: the send
    // waits for it, holding the rows as they are now.
    if landing(island.read(cx).draft(), &own) {
        match pinned {
            Some(p) => island.update(cx, |island, _| island.draft_mut().pinned = Some(p)),
            None => {
                pin(island, false, cx);
            }
        }
        return;
    }
    let (target, rows, typing, picks) = {
        let i = island.read(cx);
        let d = i.draft();
        // A pinned send reads only its own rows, never the box or rows
        // written since ⏎.
        let (rows, typing) = match &pinned {
            Some(_) => (d.snapshot(Some(&own), cx), String::new()),
            None => (d.snapshot(Some(&own), cx), d.typing.read(cx).text().to_string()),
        };
        let p = &d.picks;
        let picks = json!({
            "harness": p.harness,
            "model": p.model_id(),
            "effort": p.effort(),
            "permissionMode": p.stance(),
            "cwd": p.project,
            "useWorktree": p.worktree(),
        });
        let target = match &pinned {
            Some(p) => p.target.clone(),
            None => d.target.clone(),
        };
        (target, rows, typing, picks)
    };
    let (text, files) = draft::compose(&rows, &typing);
    let Some(target) = target else { return };
    // An image alone is a message, as in Dray's own composer; a screenshot
    // still being taken is not yet one.
    if (text.is_empty() && files.is_empty()) || island.read(cx).draft().sending {
        return;
    }
    // A finish held for this session is the turn this message follows on from.
    if let Target::Session(id) = &target {
        island.update(cx, |island, _| {
            island.done.retain(|d| d != id);
            island.prune_done();
        });
    }
    if target == Target::New && picks["cwd"].is_null() {
        island.update(cx, |island, cx| {
            island.notice = Some("Pick a project first.".into());
            cx.notify();
        });
        return;
    }
    // The message leaves the draft whole first, so nothing typed after
    // Return can join it; a pinned one takes only what it held.
    let typing_box = island.read(cx).draft().typing.clone();
    if pinned.is_none() {
        typing_box.update(cx, |t, cx| t.clear(cx));
    }
    let picked_at = pinned.as_ref().map_or(island.read(cx).draft().target_picks, |p| p.picked_at);
    let quiet = pinned.as_ref().is_some_and(|p| p.quiet);
    let clock = island.update(cx, |island, cx| {
        // A waiting send goes on its own, often as another fails; that
        // failure's notice is the reader's to read, not this send's to clear.
        if pinned.is_none() {
            island.notice = None;
        }
        let draft = island.draft_mut();
        draft.rows.retain(|r| !own.contains(&r.id));
        draft.sending = true;
        draft.list_shown = false;
        draft.menu = None;
        cx.notify();
        // A held key's send says nothing: the face stays, or the panel goes, by `hold_sent`.
        if quiet {
            sound::send();
            None
        } else {
            Some(start_flash(island, "Sent"))
        }
    });
    // The panel closes on Sent's own clock while the request runs behind
    // it; a failure brings the draft back up.
    if let Some(clock) = clock {
        let flashing = island.clone();
        cx.spawn(async move |cx| after_flash(&flashing, clock, cx).await).detach();
    }
    let island = island.clone();
    let server = |cx: &mut App, cmd: &str, args: serde_json::Value| island.read(cx).server.as_ref().map(|s| s.call(cmd, args));
    let fresh = match &target {
        Target::Session(id) => server(cx, "get_session_by_id", json!({ "sessionId": id, "turns": 0 })),
        Target::New => None,
    };
    let send_new = match &target {
        Target::New => {
            let id = draft::new_session_id();
            let mut args = picks.clone();
            args["sessionId"] = json!(id);
            args["prompt"] = json!(text);
            args["fast"] = json!(false);
            // No branch picker here, so the server reads the checkout's own.
            args["branch"] = serde_json::Value::Null;
            args["worktreeName"] = serde_json::Value::Null;
            args["baseRef"] = serde_json::Value::Null;
            args["attachmentPaths"] = json!(files);
            args["isNewSession"] = json!(true);
            args["device"] = json!("island");
            args["sentAt"] = json!(chrono::Local::now().to_rfc3339());
            server(cx, "send_msg", args).map(|reply| (id, reply))
        }
        Target::Session(_) => None,
    };
    let state = island.clone();
    cx.spawn(async move |cx| {
        let outcome: Result<String, String> = match (&target, fresh, send_new) {
            (Target::Session(id), Some(fresh), _) => {
                // The session's own settings, read fresh, as the phone's reply does.
                match wait(fresh, cx).await {
                    Ok(item) => match serde_json::from_value::<Session>(item) {
                        Ok(s) => {
                            let args = json!({
                                "sessionId": id, "prompt": text, "attachmentPaths": files,
                                "harness": s.harness, "model": s.model, "effort": s.effort,
                                "permissionMode": s.permission_mode, "fast": s.fast.unwrap_or(false),
                                "cwd": s.cwd, "branch": null, "useWorktree": false,
                                "worktreeName": null, "baseRef": null, "isNewSession": false, "device": "island",
                                "sentAt": chrono::Local::now().to_rfc3339(),
                            });
                            match cx.update(|cx| state.read(cx).server.as_ref().map(|s| s.call("send_msg", args))) {
                                Some(reply) => wait(reply, cx).await.map(|_| id.clone()),
                                None => Err("Dray's server isn't reachable.".into()),
                            }
                        }
                        Err(_) => Err("That task is gone.".into()),
                    },
                    Err(why) => Err(why),
                }
            }
            (Target::New, _, Some((id, reply))) => {
                wait(reply, cx).await.map(|_| id)
            }
            _ => Err("Dray's server isn't reachable.".into()),
        };
        cx.update(|cx| {
            match outcome {
                Ok(id) => {
                    state.update(cx, |island, _| island.draft_mut().sending = false);
                    // A pick made while the request ran is the reader's, and outranks this
                    // one: a new task picked again since is a new one, not this.
                    if state.read(cx).draft().target_picks == picked_at {
                        pick_target(&state, Target::Session(id.clone()), cx);
                    } else {
                        prefs::set("lastSession", &id);
                    }
                    if quiet {
                        hold_sent(&state, &id, cx);
                    }
                }
                Err(why) => {
                    if quiet {
                        state.update(cx, |island, _| {
                            if let Some(v) = island.voice.as_mut() {
                                v.disarm();
                            }
                            island.holding = false;
                        });
                    }
                    restore(&state, rows, typing, target, why, cx)
                }
            }
            // A send that came ready while this one ran goes now.
            release_send(&state, cx);
        });
    })
    .detach();
}

/// A send that failed behind its Sent comes back as the draft, on the target
/// it was for, the panel open on it. Anything written since stays after it,
/// in order: the failed box text becomes a row ahead of newer rows. A draft
/// begun since for somewhere else is the reader's and is left alone, so the
/// failed message goes to the clipboard instead, as on the Mac.
fn restore(island: &Entity<Island>, rows: Vec<draft::RowData>, typing: String, target: Target, why: String, cx: &mut App) {
    let typing_box = island.read(cx).draft().typing.clone();
    let now = typing_box.read(cx).text().to_string();
    let (same, empty) = {
        let d = island.read(cx).draft();
        (d.target.as_ref() == Some(&target), d.rows.is_empty() && now.trim().is_empty())
    };
    let mut why = why;
    if empty {
        typing_box.update(cx, |t, cx| t.set_text(&typing, cx));
    } else if !same {
        // Each file as its path, since a label like `[Image 1]` would lose it.
        let parts: Vec<String> = rows.iter().map(|r| r.file.clone().unwrap_or_else(|| r.text.clone())).collect();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(draft::prompt(&parts, &typing)));
        why.push_str(" The message is on the clipboard.");
    }
    island.update(cx, |island, cx| {
        island.flash = None;
        let draft = island.draft_mut();
        draft.sending = false;
        if same || empty {
            draft.target = Some(target);
            let held = std::mem::take(&mut draft.rows);
            draft.restore_rows(&rows, cx);
            if !empty && !typing.trim().is_empty() {
                draft.add_row(&typing, cx);
            }
            draft.rows.extend(held);
        }
        cx.notify();
    });
    if island.read(cx).window.is_none() {
        show(island, cx);
    } else {
        take_keys(island, cx);
    }
    // Last: opening the panel clears it.
    island.update(cx, |island, cx| {
        island.notice = Some(why);
        cx.notify();
    });
}

/// One window of ours as the platform names it, read through the raw handle,
/// and made the island's: `takes_keys` false for a window that must never
/// take the keyboard from the app being typed in, the pill's way.
fn wid_of<V: 'static>(window: &WindowHandle<V>, takes_keys: bool, cx: &mut App) -> Option<sys::Wid> {
    let id = window.update(cx, |_, window, _| sys::window_id(window)).ok().flatten()?;
    sys::adopt(id, takes_keys);
    Some(id)
}

/// The primary display's whole area, in GPUI's logical pixels.
fn screen_bounds(cx: &App) -> Bounds<Pixels> {
    cx.primary_display().map(|d| d.bounds()).unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(800.)), cx))
}

fn overlay_options(glass: bool, focus: bool, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(screen_bounds(cx))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: background(glass),
        app_id: Some("dray-island".into()),
        ..Default::default()
    }
}

/// The words said so far, cut off into a row just ahead of `before`, with
/// the microphone left open: a screenshot or a moment of ink lands where it
/// was taken in the speech. Answers once the words are placed.
fn cut_dictation(island: &Entity<Island>, before: u64, cx: &mut App) -> Option<futures::channel::oneshot::Receiver<()>> {
    let reply = call(island, "cut_transcription", json!({}), cx)?;
    let thrown = island.read(cx).draft().thrown;
    let (done, placed) = futures::channel::oneshot::channel();
    let island = island.clone();
    cx.spawn(async move |cx| {
        let timer = cx.background_executor().timer(TRANSCRIBE_WITHIN);
        let answer = match futures::future::select(reply, Box::pin(timer)).await {
            futures::future::Either::Left((answer, _)) => answer.unwrap_or_else(|_| Err("No answer from Dray.".into())),
            futures::future::Either::Right(_) => Err("Dray didn't answer in time.".into()),
        };
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                // Thrown away meanwhile: its words are void, as a stop's are.
                if island.draft().thrown != thrown {
                    return;
                }
                match answer {
                    Ok(o) => match o.get("kind").and_then(|k| k.as_str()) {
                        Some("text") => {
                            let text = o.get("value").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
                            if !text.is_empty() {
                                island.draft_mut().add_said_before(&text, before, cx);
                            }
                        }
                        // Silence before the shot is ordinary, so it says nothing.
                        Some("empty" | "noAudio") => {}
                        _ => {
                            let message = o.get("value").and_then(|v| v.get("message")).and_then(|m| m.as_str());
                            island.notice = Some(message.unwrap_or("Speech before a screenshot didn't transcribe.").to_string());
                        }
                    },
                    Err(why) => island.notice = Some(why),
                }
                cx.notify();
            })
        });
        let _ = done.send(());
    })
    .detach();
    Some(placed)
}

/// The camera, or the screenshot key: a clear overlay over the screen as it
/// is now, where a dragged region is the shot. While dictating, the words so
/// far are cut ahead of it with the microphone left open, and the panel stays
/// up over the overlay; otherwise the panel steps aside and comes back.
pub fn start_capture(island: &Entity<Island>, cx: &mut App) {
    let (busy, dictation, open) = {
        let i = island.read(cx);
        (i.shot.is_some(), i.draft().dictation, i.window.is_some())
    };
    // Claimed here, before the first wait: a second press while the first is
    // still reading the screen would otherwise start a second overlay.
    if busy || !matches!(dictation, orb::Dictation::Idle | orb::Dictation::Recording) {
        return;
    }
    let recording = dictation == orb::Dictation::Recording;
    let slot = island.update(cx, |island, cx| island.draft_mut().reserve_shot(cx));
    let cut = if recording { cut_dictation(island, slot, cx) } else { None };
    island.update(cx, |island, _| {
        island.shot = Some(ShotRun { slot, recording, was_open: open, cut, window: None, focus_before: None });
        island.camera_hovered = false;
    });
    let hidden = hide_own(island, recording, open, cx);
    sync_pill(island, cx);
    let island = island.clone();
    cx.spawn(async move |cx| {
        // The windows going away is a repaint for the apps under them.
        cx.background_executor().timer(Duration::from_millis(150)).await;
        let still = sys::screen_size().and_then(|(w, h)| sys::capture(0, 0, w, h));
        cx.update(|cx| {
            show_own(&hidden);
            let Some(still) = still else {
                island.update(cx, |island, _| island.notice = Some("Couldn't read the screen.".into()));
                return end_capture(&island, None, cx);
            };
            let scale = scale(cx);
            let image = overlay::render_image(&still);
            island.update(cx, |island, _| {
                island.shooting = Some(overlay::Shooting::new(capture::Marking::new(still), image, scale));
            });
            let state = island.clone();
            let opened = cx.open_window(overlay_options(false, true, cx), move |window, cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                cx.new(|_| overlay::CaptureOverlay::new(state, focus))
            });
            let Ok(handle) = opened else {
                return end_capture(&island, None, cx);
            };
            let xid = wid_of(&handle, true, cx);
            let before = xid.and_then(sys::take_focus);
            island.update(cx, |island, _| {
                if let Some(run) = island.shot.as_mut() {
                    run.window = Some((handle, xid));
                    run.focus_before = before;
                }
            });
            // Dictation stays in sight and in reach, over the overlay.
            if recording && let Some(id) = island.read(cx).wid {
                sys::raise(id);
            }
        });
    })
    .detach();
}

/// The island's own windows taken off the screen for a read of it: the
/// Mac's capture leaves its app's windows out, X11 and GDI cannot. Answers what to
/// put back.
fn hide_own(island: &Entity<Island>, recording: bool, open: bool, cx: &mut App) -> Hidden {
    let mut ids = Vec::new();
    if recording || !open {
        let i = island.read(cx);
        ids.extend(i.wid);
        ids.extend(i.ink_window.as_ref().and_then(|w| w.1));
        ids.extend(i.pill_wid);
    } else {
        island.update(cx, |island, _| island.stepped_aside = true);
        close(island, cx);
    }
    unmap_own(ids)
}

/// Our windows off the screen for a read of it, and which held the keyboard.
struct Hidden {
    ids: Vec<sys::Wid>,
    focused: Option<sys::Wid>,
}

fn unmap_own(ids: Vec<sys::Wid>) -> Hidden {
    let focus = sys::focus();
    let focused = focus.filter(|f| ids.contains(f));
    for id in &ids {
        sys::unmap(*id);
    }
    Hidden { ids, focused }
}

/// Puts them back. An unmapped window loses the keyboard to whatever is
/// under it, so the one that held it takes it back, or ⏎ goes to that app.
fn show_own(hidden: &Hidden) {
    for id in &hidden.ids {
        sys::map(*id);
    }
    if let Some(id) = hidden.focused {
        let _ = sys::take_focus(id);
    }
}

/// Done or Cancel on the screenshot's overlay.
pub fn finish_capture(island: &Entity<Island>, done: bool, cx: &mut App) {
    let shot = island.update(cx, |island, _| {
        let s = island.shooting.take()?;
        let image = if done { s.marking.done() } else { None };
        Some((image, s.marking.region, s.scale))
    });
    let Some((image, region, scale)) = shot else { return };
    end_capture(island, image.map(|i| (i, region.unwrap_or_default(), scale)), cx);
}

/// Puts the screen back, and the shot into the place held for it: the
/// picture flies from where it was taken into the panel first.
fn end_capture(island: &Entity<Island>, shot: Option<(image::RgbaImage, capture::Rect, f32)>, cx: &mut App) {
    let Some(run) = island.update(cx, |island, _| island.shot.take()) else { return };
    island.update(cx, |island, _| island.shooting = None);
    if let Some((window, _)) = run.window {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    if run.recording {
        // The keys go back to the panel, which dictation is still in.
        if let Some(id) = island.read(cx).wid {
            sys::raise(id);
            let _ = sys::take_focus(id);
        }
    } else {
        if let Some(before) = run.focus_before {
            sys::refocus(before);
        }
        if run.was_open {
            show(island, cx);
        }
    }
    // Back from the shot: a finish that landed meanwhile has its pill now,
    // and its clock with it, since none ran while the overlay was up.
    if island.read(cx).window.is_none() && !island.read(cx).done.is_empty() {
        start_done_clock(island, cx);
    }
    sync_pill(island, cx);
    let written = shot.as_ref().map(|(image, _, _)| capture::write(image));
    let island = island.clone();
    cx.spawn(async move |cx| {
        let path = match written {
            Some(Ok(path)) => Some(path.to_string_lossy().to_string()),
            Some(Err(err)) => {
                cx.update(|cx| island.update(cx, |island, _| island.notice = Some(format!("Couldn't save the screenshot: {err}"))));
                None
            }
            None => None,
        };
        if let (Some((image, region, scale)), Some(_)) = (&shot, &path) {
            fly(&island, image, *region, *scale, cx).await;
        }
        // The cut transcribes while the overlay is up; its words go first.
        if let Some(cut) = run.cut {
            let _ = cut.await;
        }
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                island.draft_mut().fill_shot(run.slot, path.as_deref());
                cx.notify();
            });
            release_send(&island, cx);
        });
    })
    .detach();
}

/// The picture shrinks from where it was taken into the panel, or into its
/// edge of the screen while the panel is away, so the reader sees where it
/// went: the Mac's `Capture.fly`, half a second, eased.
async fn fly(island: &Entity<Island>, image: &image::RgbaImage, region: capture::Rect, scale: f32, cx: &mut gpui::AsyncApp) {
    let from = (region.0 / scale, region.1 / scale, region.2.max(1.) / scale, region.3.max(1.) / scale);
    let k = (96. / from.2).min(72. / from.3).min(1.);
    let to_size = (from.2 * k, from.3 * k);
    let target = cx.update(|cx| {
        let screen = screen_bounds(cx);
        let i = island.read(cx);
        let (cx_, top) = (screen.center().x.as_f32(), i.placement == Placement::Top);
        let y = match (top, i.window.is_some()) {
            (true, true) => screen.top().as_f32() + 70.,
            (true, false) => screen.top().as_f32() + 20.,
            (false, true) => screen.bottom().as_f32() - 120.,
            (false, false) => screen.bottom().as_f32() - 40.,
        };
        (cx_, y)
    });
    let rendered = overlay::render_image(image);
    let opened = cx.update(|cx| {
        let mut options = overlay_options(false, false, cx);
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::new(gpui::point(px(from.0), px(from.1)), size(px(from.2), px(from.3)))));
        cx.open_window(options, move |_, cx| cx.new(|_| overlay::Flight { image: rendered }))
    });
    let Ok(handle) = opened else { return };
    let xid = cx.update(|cx| wid_of(&handle, false, cx));
    let started = std::time::Instant::now();
    loop {
        let t = (started.elapsed().as_secs_f32() / 0.5).min(1.);
        let e = orb::bezier_curve(t, 0.3, 0.0, 0.2, 1.0);
        let w = from.2 + (to_size.0 - from.2) * e;
        let h = from.3 + (to_size.1 - from.3) * e;
        let x = (from.0 + from.2 / 2.) + (target.0 - (from.0 + from.2 / 2.)) * e - w / 2.;
        let y = (from.1 + from.3 / 2.) + (target.1 - (from.1 + from.3 / 2.)) * e - h / 2.;
        if let Some(id) = xid {
            let at = |v: f32| (v * scale).round() as i32;
            sys::configure(id, at(x), at(y), at(w).max(1), at(h).max(1));
        }
        if t >= 1. {
            break;
        }
        cx.background_executor().timer(Duration::from_millis(16)).await;
    }
    cx.update(|cx| {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    });
}

/// Drawing on the screen is part of dictating: the ink's overlay is up while
/// the microphone records, letting the mouse through until Shift is held.
/// With no compositor there is nothing to see through, so the overlay waits
/// for Shift and then shows the screen as it was.
fn start_annotation(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).inking.is_some() {
        return;
    }
    // "Hold Shift to draw" until the first stroke, for the first five dictations.
    let hints: u32 = prefs::get("drawHints").unwrap_or(0);
    if hints < 5 {
        prefs::set("drawHints", hints + 1);
    }
    let scale = scale(cx);
    island.update(cx, |island, _| {
        island.inking = Some(overlay::Inking::new(scale));
        island.draw_hint = hints < 5;
    });
    if island.read(cx).glass {
        open_ink(island, cx);
        // ⇧ may already be down from before the microphone opened.
        if sys::shift_alone() {
            set_armed(island, true, cx);
        }
    }
}

fn open_ink(island: &Entity<Island>, cx: &mut App) {
    let glass = island.read(cx).glass;
    let state = island.clone();
    let Ok(handle) = cx.open_window(overlay_options(glass, false, cx), move |_, cx| cx.new(|_| overlay::InkOverlay { island: state })) else {
        return;
    };
    let xid = wid_of(&handle, false, cx);
    if let Some(id) = xid {
        // The page under the ink keeps the mouse until the pen is armed.
        let armed = island.read(cx).inking.as_ref().is_some_and(|i| i.armed);
        sys::pass_mouse(id, !armed);
    }
    island.update(cx, |island, _| island.ink_window = Some((handle, xid)));
    if let Some(id) = island.read(cx).wid {
        sys::raise(id);
    }
}

fn close_ink(island: &Entity<Island>, cx: &mut App) {
    if let Some((window, _)) = island.update(cx, |island, _| island.ink_window.take()) {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    island.update(cx, |island, _| island.ink_still = None);
}

/// Shift alone held or let go while dictating: the overlay takes the mouse
/// or lets it through. A stroke in progress keeps the mouse until it lets go.
fn set_armed(island: &Entity<Island>, armed: bool, cx: &mut App) {
    let Some(drawing) = island.update(cx, |island, cx| {
        let s = island.inking.as_mut()?;
        s.armed = armed;
        cx.notify();
        Some(s.drawing)
    }) else {
        return;
    };
    let (glass, ink) = {
        let i = island.read(cx);
        (i.glass, i.ink_window.as_ref().and_then(|w| w.1))
    };
    if glass {
        if let Some(id) = ink
            && !drawing
        {
            sys::pass_mouse(id, !armed);
        }
        return;
    }
    // No compositor: Shift freezes the screen to draw on.
    if armed && island.read(cx).ink_window.is_none() {
        let hidden = unmap_own(island.read(cx).wid.into_iter().chain(island.read(cx).pill_wid).collect());
        let island = island.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let still = sys::screen_size().and_then(|(w, h)| sys::capture(0, 0, w, h));
            cx.update(|cx| {
                show_own(&hidden);
                let Some(still) = still else { return };
                let armed = island.read(cx).inking.as_ref().is_some_and(|s| s.armed);
                if !armed || island.read(cx).inking.is_none() {
                    return;
                }
                let image = overlay::render_image(&still);
                island.update(cx, |island, _| {
                    island.ink_still = Some(still);
                    if let Some(s) = island.inking.as_mut() {
                        s.still = Some(image);
                    }
                });
                open_ink(&island, cx);
            });
        })
        .detach();
    } else if !armed {
        idle_ink(island, cx);
    }
}

/// Without a compositor the frozen screen goes once nothing on it waits to
/// be taken and the pen is down.
fn idle_ink(island: &Entity<Island>, cx: &mut App) {
    let i = island.read(cx);
    if i.glass || i.moment.is_some() {
        return;
    }
    let quiet = i.inking.as_ref().is_some_and(|s| !s.armed && !s.drawing && s.marks.is_empty());
    if quiet {
        close_ink(island, cx);
        island.update(cx, |island, _| {
            if let Some(s) = island.inking.as_mut() {
                s.still = None;
            }
        });
    }
}

/// A stroke's first touch: strokes made close together are one moment, and
/// the first of one holds its place in the draft and cuts the words before it.
pub fn stroke_began(island: &Entity<Island>, cx: &mut App) {
    island.update(cx, |island, _| {
        island.rest_clock += 1;
        island.draw_hint = false;
    });
    if island.read(cx).moment.is_some() {
        return;
    }
    let slot = island.update(cx, |island, cx| island.draft_mut().reserve_shot(cx));
    let cut = cut_dictation(island, slot, cx);
    island.update(cx, |island, _| island.moment = Some(Moment { slot, cut }));
}

/// The pen lifted: once it has rested 1.5s, the moment is taken.
pub fn stroke_ended(island: &Entity<Island>, cx: &mut App) {
    let (glass, ink, armed) = {
        let i = island.read(cx);
        (i.glass, i.ink_window.as_ref().and_then(|w| w.1), i.inking.as_ref().is_some_and(|s| s.armed))
    };
    if glass && let Some(id) = ink {
        sys::pass_mouse(id, !armed);
    }
    let clock = island.update(cx, |island, _| {
        island.rest_clock += 1;
        island.rest_clock
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        cx.update(|cx| {
            if island.read(cx).rest_clock == clock {
                take_moment(&island, cx);
            }
        });
    })
    .detach();
}

/// The moment's area with its ink, into the place held for it, and the ink
/// goes from the screen. Strokes begun after this belong to the next moment.
fn take_moment(island: &Entity<Island>, cx: &mut App) {
    let Some(moment) = island.update(cx, |island, _| island.moment.take()) else { return };
    let marks: Vec<capture::Mark> = island.update(cx, |island, cx| {
        let Some(s) = island.inking.as_mut() else { return Vec::new() };
        let taken: Vec<capture::Mark> = s.marks.iter().filter(|m| !s.claimed.contains(&m.id)).cloned().collect();
        s.claimed.extend(taken.iter().map(|m| m.id));
        cx.notify();
        taken
    });
    let area = sys::screen_size().and_then(|size| capture::moment_area(&marks, size));
    let glass = island.read(cx).glass;
    let still = island.read(cx).ink_still.clone();
    let hidden = if glass && area.is_some() {
        let i = island.read(cx);
        unmap_own(i.wid.into_iter().chain(i.ink_window.as_ref().and_then(|w| w.1)).chain(i.pill_wid).collect())
    } else {
        Hidden { ids: Vec::new(), focused: None }
    };
    let island = island.clone();
    cx.spawn(async move |cx| {
        let image = match (area, glass) {
            (Some(a), true) => {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let read = sys::capture(a.0 as i32, a.1 as i32, a.2 as u32, a.3 as u32);
                read.map(|r| {
                    let local: Vec<capture::Mark> =
                        marks.iter().map(|m| capture::Mark { id: m.id, points: m.points.iter().map(|p| (p.0 - a.0, p.1 - a.1)).collect() }).collect();
                    capture::inked(&r, &local, (0.0, 0.0, a.2, a.3))
                })
            }
            (Some(a), false) => still.as_ref().map(|s| capture::inked(s, &marks, a)),
            _ => None,
        };
        cx.update(|cx| {
            show_own(&hidden);
            if let Some(id) = island.read(cx).wid {
                sys::raise(id);
            }
            island.update(cx, |island, cx| {
                if let Some(s) = island.inking.as_mut() {
                    let taken: Vec<u64> = marks.iter().map(|m| m.id).collect();
                    s.marks.retain(|m| !taken.contains(&m.id));
                    s.claimed.retain(|id| !taken.contains(id));
                }
                cx.notify();
            });
            idle_ink(&island, cx);
        });
        let written = image.as_ref().map(capture::write);
        let path = match written {
            Some(Ok(p)) => Some(p.to_string_lossy().to_string()),
            Some(Err(err)) => {
                cx.update(|cx| island.update(cx, |island, _| island.notice = Some(format!("Couldn't save the drawing: {err}"))));
                None
            }
            None => None,
        };
        if let (Some(image), Some(a), Some(_)) = (&image, area, &path) {
            let scale = cx.update(|cx| scale(cx));
            fly(&island, image, a, scale, cx).await;
        }
        if let Some(cut) = moment.cut {
            let _ = cut.await;
        }
        cx.update(|cx| {
            island.update(cx, |island, cx| {
                island.draft_mut().fill_shot(moment.slot, path.as_deref());
                cx.notify();
            });
            release_send(&island, cx);
        });
    })
    .detach();
}

/// Takes any moment still being drawn, then puts the screen back.
fn end_annotation(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).inking.is_none() {
        return;
    }
    island.update(cx, |island, _| island.rest_clock += 1);
    take_moment(island, cx);
    island.update(cx, |island, _| {
        island.inking = None;
        island.draw_hint = false;
    });
    close_ink(island, cx);
}

/// Files dropped on the panel ride the message as rows, folders left out,
/// since the server skips them.
pub fn drop_files(island: &Entity<Island>, paths: &[std::path::PathBuf], cx: &mut App) {
    island.update(cx, |island, cx| {
        for p in paths.iter().filter(|p| p.is_file()) {
            island.draft_mut().add_file(&p.to_string_lossy(), cx);
        }
        cx.notify();
    });
}

/// How long the done pill stays up on its own: the Mac's `doneFor`.
const DONE_FOR: Duration = Duration::from_secs(6);

/// Dray says `id` finished where its banner would have, or with `note` what
/// a bot's tasks wait on. One this island has not read yet waits for the
/// index a while, then is dropped: a pill keyed to a guess opens nothing.
fn finished(island: &Entity<Island>, id: String, note: Option<String>, rows: Vec<bots::WaitingTask>, tries: u32, waited: bool, cx: &mut App) {
    if island.read(cx).session(&id).is_none() {
        if tries < 20 {
            let island = island.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                cx.update(|cx| finished(&island, id, note, rows, tries + 1, waited, cx));
            })
            .detach();
        }
        return;
    }
    if note.is_none() {
        let i = island.read(cx);
        // One meant for a bot is nothing here.
        if i.session(&id).is_some_and(Session::reports_to_bot) {
            return;
        }
        // A reply is its own bubble, or a bot's read aloud. Dray's word and the
        // turn's own event race, so Done waits a little for the bubble and shows
        // where none came: a turn with no words, a failed one, or one missed.
        if !waited && (i.labs.bubbles || (i.speaks() && i.bot(&id).is_some())) {
            let island = island.clone();
            cx.spawn(async move |cx| {
                for _ in 0..10 {
                    // Taken, so a later turn with no words of its own still gets its Done.
                    let taken = cx.update(|cx| {
                        island.update(cx, |i, _| i.replied.remove(&id).is_some_and(|at| at.elapsed() < Duration::from_secs(15)))
                    });
                    if taken {
                        return;
                    }
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                }
                cx.update(|cx| finished(&island, id, None, rows, 0, true, cx));
            })
            .detach();
            return;
        }
    }
    let shown = island.read(cx).window.is_some();
    let covered = shown || !island.read(cx).asks.attention().is_empty();
    island.update(cx, |island, cx| {
        // A bot's turn ending beside its waiting notice must not turn the notice into "Done".
        let kept = note.or_else(|| island.notes.get(&id).cloned());
        let kept_rows = if rows.is_empty() { island.waiting.get(&id).cloned().unwrap_or_default() } else { rows };
        island.done.retain(|d| *d != id);
        island.done.push(id.clone());
        island.prune_done();
        if let Some(kept) = kept {
            island.notes.insert(id.clone(), kept);
        }
        if !kept_rows.is_empty() {
            island.waiting.insert(id.clone(), kept_rows);
        }
        if covered {
            island.unseen_done.insert(id);
        } else {
            island.unseen_done.remove(&id);
        }
        // Its pill only hangs while the panel is shut, so its clock starts
        // then, and one already running must not clear this with it.
        if shown {
            island.held_done = true;
            island.done_clock += 1;
        }
        cx.notify();
    });
    if !shown {
        announce(island, cx);
        start_done_clock(island, cx);
    }
    sync_pill(island, cx);
}

/// The panel or the attention pill now covers the done pill: what it
/// already showed is spent, not brought back when it is uncovered.
fn cover_done(island: &Entity<Island>, cx: &mut App) {
    island.update(cx, |island, cx| {
        let unseen = island.unseen_done.clone();
        island.done.retain(|d| unseen.contains(d));
        island.prune_done();
        // Any still unseen waits, its clock stopped until it is.
        island.done_clock += 1;
        cx.notify();
    });
}

/// The panel shut: a finish held under it is announced now, as the pill.
fn released_done(island: &Entity<Island>, cx: &mut App) {
    if island.read(cx).stepped_aside {
        return;
    }
    let (held, empty_asks, any) = {
        let i = island.read(cx);
        (i.held_done, i.asks.attention().is_empty(), !i.done.is_empty())
    };
    island.update(cx, |island, _| {
        island.held_done = false;
        if empty_asks {
            island.unseen_done.clear();
        }
    });
    if held && any {
        announce(island, cx);
    }
    if any {
        start_done_clock(island, cx);
    }
}

fn start_done_clock(island: &Entity<Island>, cx: &mut App) {
    let clock = island.update(cx, |island, _| {
        island.done_clock += 1;
        island.done_clock
    });
    let island = island.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(DONE_FOR).await;
        cx.update(|cx| {
            // Only a pill on screen runs out; one under the panel or the
            // attention pill waits.
            let i = island.read(cx);
            // Nor one hidden under a screenshot's overlay.
            if clock == i.done_clock && !i.done_hovered && i.window.is_none() && i.shot.is_none() && i.asks.attention().is_empty() {
                clear_done(&island, cx);
            }
        });
    })
    .detach();
}

fn clear_done(island: &Entity<Island>, cx: &mut App) {
    island.update(cx, |island, cx| {
        island.done.clear();
        island.prune_done();
        island.done_expanded = false;
        // The pill goes from under the pointer, which never hears it leave.
        island.done_hovered = false;
        cx.notify();
    });
    sync_pill(island, cx);
}

/// The pointer on the done pill: held up while it is there, and several
/// grow a row each; a beat before shutting, so a pointer grazing the edge
/// it just grew past does not flicker it.
pub fn done_hovered(island: &Entity<Island>, hovered: bool, cx: &mut App) {
    let (several, clock) = island.update(cx, |island, cx| {
        island.done_hovered = hovered;
        island.collapse_clock += 1;
        // Several grow a row each, and a bot's waiting notice its cards.
        let grows = island.done.len() > 1 || island.waiting.values().any(|rows| !rows.is_empty());
        if hovered && grows {
            island.done_expanded = true;
        }
        cx.notify();
        (grows, island.collapse_clock)
    });
    if hovered {
        return;
    }
    start_done_clock(island, cx);
    if several {
        let island = island.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            cx.update(|cx| {
                island.update(cx, |island, cx| {
                    if island.collapse_clock == clock {
                        island.done_expanded = false;
                        cx.notify();
                    }
                })
            });
        })
        .detach();
    }
}

/// A finished session's title clicked: the island opens on it, and the
/// news is spent.
pub fn open_done(island: &Entity<Island>, id: String, cx: &mut App) {
    clear_done(island, cx);
    pick_target(island, Target::Session(id), cx);
    show(island, cx);
}

/// The done pill's Open in app: Dray comes forward on the session, and its
/// sidebar already marks the rest unread.
pub fn open_done_in_app(island: &Entity<Island>, id: String, cx: &mut App) {
    clear_done(island, cx);
    show_in_app(island, id, cx);
}

/// A waiting task's card clicked: Dray comes forward on the task, as the bot
/// chat card's Ctrl-click does.
pub fn open_waiting(island: &Entity<Island>, task_id: String, cx: &mut App) {
    open_done_in_app(island, task_id, cx);
}

/// A waiting card's Merge or its confirm, by task id.
pub fn set_merge(island: &Entity<Island>, task_id: &str, f: impl FnOnce(&mut MergeState), cx: &mut App) {
    island.update(cx, |island, cx| {
        f(island.merges.entry(task_id.to_string()).or_default());
        cx.notify();
    });
}

/// Lands a waiting task's PR with `method` the bot chat card's way —
/// `merge_pr` settling the task — then its card goes, and the pill with the
/// last of them. A failure's reason is drawn on the card.
pub fn merge_waiting(island: &Entity<Island>, chat: String, task_id: String, method: &'static str, cx: &mut App) {
    let task = island.read(cx).waiting.get(&chat).and_then(|rows| rows.iter().find(|t| t.id == task_id)).cloned();
    let Some(task) = task else { return };
    let Some(pr) = task.pr.clone() else { return };
    // Checked here, not only on the button: a second click queued before the
    // card redraws would otherwise send a second merge for the same task.
    if island.read(cx).merges.get(&task_id).is_some_and(|m| m.merging) || island.read(cx).server.is_none() {
        return;
    }
    set_merge(island, &task_id, |m| *m = MergeState { merging: true, ..Default::default() }, cx);
    // The app names another machine's repo `dray://<machine>/<path>`, which
    // this computer's server cannot reach, so the card offers no Merge there.
    let cwd = island.read(cx).session(&task.id).map_or(task.project_path.clone(), |s| s.project_path.clone());
    let args = json!({ "cwd": cwd, "number": pr.number, "method": method, "settle": task.id });
    let Some(reply) = island.read(cx).server.as_ref().map(|s| s.call("merge_pr", args)) else { return };
    let island = island.clone();
    cx.spawn(async move |cx| {
        // `wait`'s 30s is too short for a merge, which runs `gh` and may wait on GitHub.
        let answer = reply.await.unwrap_or_else(|_| Err("The connection to Dray's server dropped.".into()));
        cx.update(|cx| match answer {
            Ok(_) => {
                island.update(cx, |island, cx| {
                    if let Some(rows) = island.waiting.get_mut(&chat) {
                        rows.retain(|t| t.id != task_id);
                        if rows.is_empty() {
                            island.done.retain(|d| *d != chat);
                        }
                    }
                    island.prune_done();
                    // A pill emptied under the pointer never hears it leave.
                    if island.done.is_empty() {
                        island.done_hovered = false;
                        island.done_expanded = false;
                    }
                    cx.notify();
                });
                sync_pill(&island, cx);
            }
            Err(why) => set_merge(&island, &task_id, |m| *m = MergeState { failed: Some(why), ..Default::default() }, cx),
        });
    })
    .detach();
}

/// The done pill is the pill drawn while the panel is shut and no card waits.
pub fn done_pill_up(i: &Island) -> bool {
    i.window.is_none() && i.shot.is_none() && i.asks.attention().is_empty() && !i.done.is_empty()
}

/// Holds Esc and Super+⏎ exactly while the done pill is up.
fn sync_done_keys(island: &Entity<Island>, cx: &mut App) {
    let (want, has) = {
        let i = island.read(cx);
        (done_pill_up(i), i.done_keys.is_some())
    };
    if want && !has {
        let Some(tx) = island.read(cx).tx.clone() else { return };
        let keys = sys::grab_done_keys(move |key| {
            let _ = tx.unbounded_send(Msg::DoneKey(key));
        });
        island.update(cx, |island, _| island.done_keys = keys);
    } else if !want && has {
        island.update(cx, |island, _| island.done_keys = None);
    }
}

fn done_key(island: &Entity<Island>, key: sys::DoneKey, cx: &mut App) {
    if !done_pill_up(island.read(cx)) {
        return;
    }
    match key {
        sys::DoneKey::Dismiss => clear_done(island, cx),
        sys::DoneKey::OpenInApp => {
            if let Some(id) = island.read(cx).done.last().cloned() {
                open_done_in_app(island, id, cx);
            }
        }
    }
}

/// Dray's Settings wrote a pick: placement and layout read again, and the
/// panel shown in them, since both are only judged on screen.
fn prefs_changed(island: &Entity<Island>, cx: &mut App) {
    let p = prefs::read();
    let moved = island.read(cx).placement != p.placement;
    island.update(cx, |island, cx| {
        island.placement = p.placement;
        island.mode = p.mode;
        island.transcript = p.transcript;
        cx.notify();
    });
    if island.read(cx).window.is_some() {
        if moved {
            // GPUI has no move for a window it made, so the panel is made again there.
            close(island, cx);
            show(island, cx);
        }
    } else {
        // The pill, if up, is placed at its next showing.
        sync_pill(island, cx);
        open(island, cx);
    }
}

/// The top of the work area in GPUI pixels: under a panel bar that reserves the top edge.
fn work_top(cx: &App) -> f32 {
    sys::work_area().map_or(0., |(_, y, _, _)| y as f32 / scale(cx))
}

/// The reader's key alone. A tap is what it always was; with Hold to talk
/// on, the key held past a tap's length alone is push-to-talk, and a key,
/// click or scroll meanwhile cancels it.
fn key_edge(island: &Entity<Island>, edge: tap::Edge, cx: &mut App) {
    match edge {
        tap::Edge::Down => {
            let clock = island.update(cx, |i, _| {
                i.key_clock += 1;
                i.key_down = Some(i.key_clock);
                i.key_clock
            });
            let island = island.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(tap::TAP).await;
                cx.update(|cx| {
                    // Read at every press, so Settings' switch lands without a restart.
                    if island.read(cx).key_down == Some(clock) && prefs::lab("hold") {
                        hold_began(&island, cx);
                    }
                });
            })
            .detach();
        }
        tap::Edge::Tap => {
            island.update(cx, |i, _| i.key_down = None);
            toggle(island, cx);
        }
        tap::Edge::Held | tap::Edge::Broken => {
            island.update(cx, |i, _| i.key_down = None);
            let end = match edge {
                tap::Edge::Held => {
                    let Some(start) = island.read(cx).hold.as_ref().map(|h| h.start) else { return };
                    // Timed at the release, not after the microphone's start, which can run long.
                    HoldEnd::Released(start.elapsed())
                }
                _ => HoldEnd::Cancelled,
            };
            let set_up = island.update(cx, |i, _| {
                let h = i.hold.as_mut()?;
                h.ended.get_or_insert(end);
                Some(h.set_up)
            });
            if set_up == Some(true) {
                finish_hold(island, cx);
            }
        }
    }
}

/// The key held: push-to-talk to the chat Dray has open when it is in
/// front, else to the session the island has picked. It pauses a reply being
/// read aloud and opens the panel listening, as the face alone, without
/// taking the keys.
fn hold_began(island: &Entity<Island>, cx: &mut App) {
    let (busy, opened) = {
        let i = island.read(cx);
        let busy = i.hold.is_some() || i.shot.is_some() || !matches!(i.draft().dictation, orb::Dictation::Idle | orb::Dictation::Recording);
        (busy, i.window.is_none())
    };
    if busy {
        return;
    }
    island.update(cx, |i, _| {
        if let Some(v) = i.voice.as_mut() {
            v.pause();
        }
        // The key went down when a press became a hold, a tap's length before this.
        i.hold = Some(HoldRun { start: std::time::Instant::now() - tap::TAP, set_up: false, ended: None });
        i.hold_opened = opened;
    });
    // Over Dray, the chat its window has open; elsewhere, the island's own pick.
    let ask = (opened && sys::dray_in_front()).then(|| call(island, "selected_session", json!({}), cx)).flatten();
    let island = island.clone();
    cx.spawn(async move |cx| {
        let picked = match ask {
            Some(reply) => {
                let timer = cx.background_executor().timer(Duration::from_millis(500));
                match futures::future::select(reply, Box::pin(timer)).await {
                    futures::future::Either::Left((Ok(Ok(serde_json::Value::String(id))), _)) => Some(id),
                    _ => None,
                }
            }
            None => None,
        };
        cx.update(|cx| {
            if let Some(id) = picked.filter(|id| island.read(cx).session(id).is_some()) {
                pick_target(&island, Target::Session(id), cx);
            }
            if island.read(cx).hold.as_ref().is_some_and(|h| h.ended.is_none()) {
                show_as(&island, false, cx);
                // After the show, which clears it, so no frame draws the draft.
                island.update(cx, |i, cx| {
                    i.holding = true;
                    cx.notify();
                });
                if island.read(cx).draft().dictation == orb::Dictation::Idle {
                    start_dictation(&island, cx);
                }
            }
            let ended = island.update(cx, |i, _| {
                let h = i.hold.as_mut()?;
                h.set_up = true;
                Some(h.ended.is_some())
            });
            if ended == Some(true) {
                finish_hold(&island, cx);
            }
        });
    })
    .detach();
}

/// The hold is over and its setup has run: a release long enough to hold
/// words sends them, a bot's answer read aloud after; anything shorter, or
/// a chord, throws them away. Speech the hold paused carries on either way.
fn finish_hold(island: &Entity<Island>, cx: &mut App) {
    let Some(end) = island.read(cx).hold.as_ref().and_then(|h| h.ended) else { return };
    // The microphone is still opening: the words are its once it is.
    if island.read(cx).draft().dictation == orb::Dictation::Starting {
        let island = island.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            cx.update(|cx| finish_hold(&island, cx));
        })
        .detach();
        return;
    }
    island.update(cx, |i, _| {
        i.hold = None;
        if let Some(v) = i.voice.as_mut() {
            v.resume();
        }
    });
    let length = match end {
        HoldEnd::Cancelled => return drop_hold(island, cx),
        HoldEnd::Released(length) => length,
    };
    // Too short to hold words.
    if length <= Duration::from_millis(600) {
        return drop_hold(island, cx);
    }
    let key = island.read(cx).draft().session().map(str::to_string);
    let recording = island.read(cx).draft().dictation == orb::Dictation::Recording;
    // A new task's draft keeps the words, shown: a hold never starts a task.
    // A microphone that never opened leaves its reason on the panel.
    let Some(key) = key.filter(|_| recording) else {
        stop_dictation(island, false, cx);
        island.update(cx, |i, cx| {
            i.holding = false;
            cx.notify();
        });
        return take_keys(island, cx);
    };
    island.update(cx, |i, _| {
        let bot = i.bot(&key).is_some();
        let arm = bot && (i.speaks() || i.labs.bubbles);
        if let Some(v) = i.voice.as_mut().filter(|_| arm) {
            v.arm(&key);
        }
        i.quiet_next = true;
    });
    stop_dictation(island, true, cx);
    voice_changed(island, cx);
}

/// A hold that said nothing: its words thrown away, and the panel it opened put away.
fn drop_hold(island: &Entity<Island>, cx: &mut App) {
    throw_away(island, cx);
    if island.read(cx).hold_opened {
        close(island, cx);
    } else {
        island.update(cx, |i, cx| {
            i.holding = false;
            cx.notify();
        });
    }
    voice_changed(island, cx);
}

/// A held send's words did not become a message: a failed run shows its
/// draft and notice, the one time the panel shows them; nothing heard closes
/// as a short hold does.
fn hold_said_nothing(island: &Entity<Island>, placed: bool, cx: &mut App) {
    island.update(cx, |i, _| {
        if let Some(v) = i.voice.as_mut() {
            v.disarm();
        }
        i.draft_mut().pinned = None;
    });
    let kept = {
        let d = island.read(cx).draft();
        !d.rows.is_empty() || !d.typing.read(cx).text().trim().is_empty()
    };
    if placed && !kept && island.read(cx).hold_opened {
        close(island, cx);
    } else {
        island.update(cx, |i, cx| {
            i.holding = false;
            cx.notify();
        });
        take_keys(island, cx);
    }
    voice_changed(island, cx);
}

/// A held send went: a bot's face stays up, small, through its turn and its
/// spoken reply; anyone else's send closes. With bubbles on, the face by the
/// reply's bubble does the talking instead.
fn hold_sent(island: &Entity<Island>, id: &str, cx: &mut App) {
    let keep = {
        let i = island.read(cx);
        let waiting = i.voice.as_ref().is_some_and(|v| v.waiting_key().is_some() || v.state() != voice::State::Idle);
        i.bot(id).is_some() && !i.labs.bubbles && waiting
    };
    if keep {
        // The hold is over; `awaiting` and `speaking` keep the face up from here, and let it close.
        island.update(cx, |i, cx| {
            // Only a panel the hold put up is the voice's to take down after the reply.
            i.voice_opened = i.hold_opened;
            i.holding = false;
            cx.notify();
        });
    } else {
        close(island, cx);
    }
}

/// The panel up without the keys takes them now: the reader has a draft to write.
fn take_keys(island: &Entity<Island>, cx: &mut App) {
    let (wid, keyed) = {
        let i = island.read(cx);
        (i.wid, i.keyed)
    };
    let Some(wid) = wid.filter(|_| !keyed) else { return };
    let before = sys::take_focus(wid);
    island.update(cx, |i, cx| {
        i.keyed = true;
        i.holding = false;
        i.voice_opened = false;
        i.focus = before.map(|b| (wid, b));
        i.draft_mut().want_focus = Some(Field::Typing);
        cx.notify();
    });
}

/// Every main-thread turn's prompt, words and end, from every session: a
/// turn ending, however it was asked, is read aloud or drawn as a bubble in
/// place of the done pill. Not while Dray is in front, where the reader
/// already reads it, nor from a bot filed in another space, unless a held send
/// asked for it.
fn heard(island: &Entity<Island>, key: String, turn: server::Turn, cx: &mut App) {
    let (text, asked) = island.update(cx, |i, _| {
        let v = i.voice.as_mut();
        let asked = match (&turn, v) {
            (server::Turn::Prompt { typed: true, .. }, Some(v)) => {
                v.landed(&key);
                false
            }
            (server::Turn::Ended { .. }, Some(v)) => v.answered(&key),
            _ => false,
        };
        (i.bubbles.finished(&key, &turn), asked)
    });
    let ok = {
        let i = island.read(cx);
        text.is_some() && (asked || !(sys::dray_in_front() || i.hushed(&key))) && !i.session(&key).is_some_and(Session::reports_to_bot)
    };
    if let (true, Some(text)) = (ok, text) {
        let title = island.read(cx).title(&key);
        island.update(cx, |i, _| {
            let bot = i.bot(&key).map(|b| b.id.clone());
            // A bot's reply read aloud shows its bubble with its first sound.
            if let Some(bot) = bot.as_deref().filter(|_| i.speaks()) {
                let voice = prefs::phonon_voice();
                if let Some(v) = i.voice.as_mut() {
                    v.say(&text, bot, &key, asked, &voice);
                }
                i.replied.insert(key.clone(), std::time::Instant::now());
            } else if i.labs.bubbles {
                i.bubbles.add(&key, bot.as_deref(), &title, &text);
                i.replied.insert(key.clone(), std::time::Instant::now());
            }
        });
        bubbles::sync(island, cx);
    }
    voice_changed(island, cx);
}

/// The voice's worker: a reply's first sound puts its bubble up.
fn voice_event(island: &Entity<Island>, event: voice::Event, cx: &mut App) {
    let shown = island.update(cx, |i, _| i.voice.as_mut().and_then(|v| v.event(event)));
    if let Some(r) = shown {
        show_bubbles(island, vec![r], cx);
    }
    voice_changed(island, cx);
}

/// Replies the voice is done with, or never got to, as bubbles where those are on.
fn show_bubbles(island: &Entity<Island>, replies: Vec<voice::Reply>, cx: &mut App) {
    if replies.is_empty() || !island.read(cx).labs.bubbles {
        return;
    }
    island.update(cx, |i, _| {
        for r in replies {
            let title = i.title(&r.key);
            i.bubbles.add(&r.key, Some(&r.bot), &title, &r.text);
        }
    });
    bubbles::sync(island, cx);
}

/// A reply read aloud puts the panel up on its bot, drawn as recording is,
/// and takes it down after; with bubbles on, the face by its bubble talks
/// instead. Never keyed: it lands while the reader works elsewhere.
fn voice_changed(island: &Entity<Island>, cx: &mut App) {
    watch_dray(island, cx);
    let (state, key, waiting, bubbles_on, shown, opened, holding, idle, target) = {
        let i = island.read(cx);
        let v = i.voice.as_ref();
        (
            v.map_or(voice::State::Idle, voice::Voice::state),
            v.and_then(|v| v.front().map(|r| r.key.clone())),
            v.is_some_and(|v| v.waiting_key().is_some()),
            i.labs.bubbles,
            i.window.is_some(),
            i.voice_opened,
            i.holding,
            i.draft().dictation == orb::Dictation::Idle,
            i.draft().session().map(str::to_string),
        )
    };
    match key {
        Some(key) if state != voice::State::Idle && !bubbles_on => {
            // The next reply is another bot's: its face takes over, unless the reader is talking.
            if shown && opened && !holding && idle && target.as_deref() != Some(&key) {
                pick_target(island, Target::Session(key.clone()), cx);
            }
            if !shown {
                pick_target(island, Target::Session(key), cx);
                show_as(island, false, cx);
                island.update(cx, |i, _| i.voice_opened = true);
            }
        }
        _ if state == voice::State::Idle && !waiting && opened => {
            island.update(cx, |i, _| i.voice_opened = false);
            if shown && idle && !holding {
                close(island, cx);
            }
        }
        _ => {}
    }
    island.update(cx, |_, cx| cx.notify());
}

/// While the voice has something to say: Dray coming to the front quiets
/// it, bubbles and all, bar a held send's answer.
fn watch_dray(island: &Entity<Island>, cx: &mut App) {
    let start = island.update(cx, |i, _| {
        let busy = i.voice.as_ref().is_some_and(|v| v.front().is_some());
        let start = busy && !i.voice_watch;
        if start {
            i.voice_watch = true;
            i.dray_front = sys::dray_in_front();
        }
        start
    });
    if !start {
        return;
    }
    let island = island.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let front = sys::dray_in_front();
            let go_on = cx.update(|cx| {
                let came = island.update(cx, |i, _| {
                    let came = front && !i.dray_front;
                    i.dray_front = front;
                    if came && let Some(v) = i.voice.as_mut() {
                        v.dray_seen();
                    }
                    came
                });
                if came {
                    voice_changed(&island, cx);
                }
                island.update(cx, |i, _| {
                    let busy = i.voice.as_ref().is_some_and(|v| v.front().is_some());
                    i.voice_watch = busy;
                    busy
                })
            });
            if !go_on {
                break;
            }
        }
    })
    .detach();
}

/// A bubble let go: clicked, Dray opens on its chat; thrown, it goes. Either
/// way its reply's voice goes with it.
pub fn bubble_released(island: &Entity<Island>, release: bubbles::Release, cx: &mut App) {
    let (m, open) = match release {
        bubbles::Release::Clicked(m) => (m, true),
        bubbles::Release::Thrown(m) => (m, false),
    };
    island.update(cx, |i, _| {
        if let Some(v) = i.voice.as_mut() {
            v.skip(&m.key, &m.text);
        }
    });
    if open {
        show_in_app(island, m.key.clone(), cx);
    }
    bubbles::sync(island, cx);
    voice_changed(island, cx);
}

/// Dray's Settings turned a Labs switch: off, bubbles go at once and the
/// voice goes quiet and lets go of its model.
fn labs_changed(island: &Entity<Island>, cx: &mut App) {
    let labs = Labs::read();
    let replies = island.update(cx, |i, _| {
        let was = std::mem::replace(&mut i.labs, labs);
        if was.bubbles && !labs.bubbles {
            i.bubbles.clear_all();
        }
        if was.voice && !labs.voice { i.voice.as_mut().map(voice::Voice::unload).unwrap_or_default() } else { Vec::new() }
    });
    show_bubbles(island, replies, cx);
    bubbles::sync(island, cx);
    voice_changed(island, cx);
}

/// The panel's orb or face clicked while a reply is read aloud: quiet.
pub fn stop_voice(island: &Entity<Island>, cx: &mut App) {
    let replies = island.update(cx, |i, _| i.voice.as_mut().map(voice::Voice::stop).unwrap_or_default());
    show_bubbles(island, replies, cx);
    voice_changed(island, cx);
}
