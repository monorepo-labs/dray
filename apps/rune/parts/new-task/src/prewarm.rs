//! When an agent is warmed ahead of the send, and when it is let go
//! (`lib/prewarm.ts`). A plain machine told the time: each call answers what to
//! ask the server for, and [`Prewarm::due`] when to call [`Prewarm::tick`].

use ui_base::cloud::BoatTarget;
use ui_base::store::Pick;

/// How long a warm agent outlives the last keystroke, or the end of dictation.
/// Each costs about 200MB.
pub const COOL_MS: i64 = 60_000;
/// How long a warm sandbox does. It bills while it runs.
pub const MACHINE_COOL_MS: i64 = 120_000;
/// How often a reader still typing, or dictating, tells the server so. Its own
/// drop comes at 90s unasked.
pub const REFRESH_MS: i64 = 30_000;

/// What the next task would start on.
#[derive(Clone, Debug, PartialEq)]
pub struct Warm {
    pub picks: Pick,
    pub cwd: String,
    /// Set where the task gets a sandbox of its own: that is what warms, and
    /// the agent then warms on it.
    pub machine: Option<BoatTarget>,
    /// The server only fetches the commit the tree starts from, and holds nothing.
    pub worktree: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Machine,
    Nothing,
    Agent,
}

impl Warm {
    fn kind(&self) -> Kind {
        match self {
            Warm { machine: Some(_), .. } => Kind::Machine,
            Warm { worktree: true, .. } => Kind::Nothing,
            _ => Kind::Agent,
        }
    }
}

/// Something to ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Agent(Warm),
    /// By its folder.
    DropAgent(String),
    Machine(Warm),
    DropMachine,
}

pub struct Prewarm {
    picks: Option<Warm>,
    warm: Option<Warm>,
    asked_at: i64,
    typed_at: i64,
    dictating: bool,
    cool_at: Option<i64>,
    beat_at: Option<i64>,
}

/// Far enough back that nothing counts as recent, and still safe to subtract.
const NEVER: i64 = i64::MIN / 2;

impl Default for Prewarm {
    fn default() -> Self {
        Prewarm {
            picks: None,
            warm: None,
            asked_at: 0,
            typed_at: NEVER,
            dictating: false,
            cool_at: None,
            beat_at: None,
        }
    }
}

impl Prewarm {
    /// The picks the new-task composer would send on, or `None` where it is not
    /// up or cannot start warm. A change never warms by itself: only what is
    /// already warm moves onto the new picks. A sandbox and a worktree's fetch
    /// are the exceptions while the reader is writing, the one being the long
    /// wait and the other holding nothing.
    pub fn set_picks(&mut self, next: Option<Warm>, now: i64) -> Vec<Ask> {
        if self.picks == next {
            return Vec::new();
        }
        self.picks = next;
        let mut out = Vec::new();
        let moved = |warm: &Warm| match &self.picks {
            Some(next) => warm.kind() != next.kind() || (warm.machine.is_some() && warm.machine != next.machine),
            None => warm.machine.is_some(),
        };
        if self.warm.as_ref().is_some_and(moved) {
            out.extend(self.warm.take().and_then(release));
        }
        let writing = self.dictating || now - self.typed_at < MACHINE_COOL_MS;
        let starts = |picks: &Warm| self.warm.is_some() || (picks.kind() != Kind::Agent && writing);
        if self.picks.as_ref().is_some_and(starts) {
            out.extend(self.ask(true, now));
            if !self.dictating {
                self.cool_later(now);
            }
        }
        out
    }

    pub fn picks(&self) -> Option<&Warm> {
        self.picks.as_ref()
    }

    /// A keystroke in the new-task composer.
    pub fn typed(&mut self, now: i64) -> Vec<Ask> {
        self.typed_at = now;
        if self.picks.is_none() {
            return Vec::new();
        }
        let out = self.ask(false, now);
        if !self.dictating {
            self.cool_later(now);
        }
        out.into_iter().collect()
    }

    /// Dictation starting or ending. Held warm all the way through, the
    /// cool-down starting once it ends.
    pub fn dictating(&mut self, on: bool, now: i64) -> Vec<Ask> {
        if on == self.dictating {
            return Vec::new();
        }
        self.dictating = on;
        self.beat_at = None;
        if on {
            if self.picks.is_none() {
                return Vec::new();
            }
            self.cool_at = None;
            self.beat_at = Some(now + REFRESH_MS);
            return self.ask(false, now).into_iter().collect();
        }
        self.typed_at = now;
        if self.warm.is_some() {
            self.cool_later(now);
        }
        Vec::new()
    }

    /// The send took the warm sandbox, so nothing here drops it from now on.
    pub fn took_machine(&mut self) {
        if self.warm.as_ref().is_some_and(|w| w.machine.is_some()) {
            self.cool_at = None;
            self.warm = None;
        }
    }

    /// When [`Prewarm::tick`] next has something to do.
    pub fn due(&self) -> Option<i64> {
        self.cool_at.into_iter().chain(self.beat_at).min()
    }

    pub fn tick(&mut self, now: i64) -> Vec<Ask> {
        let mut out = Vec::new();
        if self.beat_at.is_some_and(|at| at <= now) {
            self.beat_at = Some(now + REFRESH_MS);
            out.extend(self.ask(true, now));
        }
        if self.cool_at.is_some_and(|at| at <= now) {
            self.cool_at = None;
            if !self.dictating {
                out.extend(self.warm.take().and_then(release));
            }
        }
        out
    }

    fn ask(&mut self, force: bool, now: i64) -> Option<Ask> {
        let picks = self.picks.clone()?;
        if picks.machine.is_some() {
            self.warm = Some(picks.clone());
            return Some(Ask::Machine(picks));
        }
        if !force && self.warm.as_ref() == Some(&picks) && now - self.asked_at < REFRESH_MS {
            return None;
        }
        self.warm = Some(picks.clone());
        self.asked_at = now;
        Some(Ask::Agent(picks))
    }

    /// Counted from the last keystroke, not from the call: the hold differs by
    /// kind, and a pick can change the kind after the keystroke.
    fn cool_later(&mut self, now: i64) {
        let machine = self.warm.as_ref().is_some_and(|w| w.machine.is_some());
        let hold = if machine { MACHINE_COOL_MS } else { COOL_MS };
        self.cool_at = Some((self.typed_at + hold).max(now));
    }
}

fn release(held: Warm) -> Option<Ask> {
    match held.kind() {
        Kind::Machine => Some(Ask::DropMachine),
        Kind::Agent => Some(Ask::DropAgent(held.cwd)),
        Kind::Nothing => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::dray_core::{
        events::ApprovalPolicy,
        harness::Harness,
        models::{Effort, ModelId},
    };

    /// A clock, and what was asked for as it ran.
    #[derive(Default)]
    struct Run {
        warm: Prewarm,
        now: i64,
        asked: Vec<Ask>,
    }

    impl Run {
        fn picks(&mut self, next: Option<Warm>) {
            let asks = self.warm.set_picks(next, self.now);
            self.asked.extend(asks);
        }
        fn typed(&mut self) {
            let asks = self.warm.typed(self.now);
            self.asked.extend(asks);
        }
        fn dictating(&mut self, on: bool) {
            let asks = self.warm.dictating(on, self.now);
            self.asked.extend(asks);
        }
        fn pass(&mut self, ms: i64) {
            let end = self.now + ms;
            while let Some(at) = self.warm.due().filter(|at| *at <= end) {
                self.now = at;
                let asks = self.warm.tick(at);
                self.asked.extend(asks);
            }
            self.now = end;
        }
        fn log(&self) -> Vec<String> {
            let line = |ask: &Ask| match ask {
                Ask::Agent(w) => format!("prewarm {}", w.picks.model),
                Ask::DropAgent(cwd) => format!("drop {cwd}"),
                Ask::Machine(w) => {
                    let size = w.machine.as_ref().and_then(|m| m.size.as_deref());
                    format!("machine {} {}", size.unwrap_or("-"), w.picks.model)
                }
                Ask::DropMachine => "drop machine".into(),
            };
            self.asked.iter().map(line).collect()
        }
    }

    fn model_id(id: &str) -> ModelId {
        serde_json::from_value(id.into()).unwrap()
    }
    fn on(model: &str) -> Warm {
        Warm {
            picks: Pick {
                harness: Harness::ClaudeCode,
                model: model_id(model),
                effort: Some(Effort::Low),
                permission_mode: ApprovalPolicy::Auto,
                fast: false,
            },
            cwd: "/p".into(),
            machine: None,
            worktree: false,
        }
    }
    fn sandbox(size: &str) -> Warm {
        Warm {
            machine: Some(BoatTarget {
                cwd: "/p".into(),
                remote: "github.com/o/r".into(),
                size: Some(size.into()),
                key: "local".into(),
                provider: "boat".into(),
            }),
            ..on("haiku")
        }
    }
    fn tree() -> Warm {
        Warm {
            worktree: true,
            ..on("haiku")
        }
    }
    /// A run long after the clock's zero, as the real one is.
    fn run() -> Run {
        Run {
            now: 1_000_000_000,
            ..Run::default()
        }
    }

    #[test]
    fn waits_for_the_reader_to_type_then_drops_a_minute_after_the_last_keystroke() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        assert!(r.asked.is_empty());
        r.typed();
        r.typed();
        assert_eq!(r.log(), ["prewarm haiku"]);
        r.pass(COOL_MS - 1);
        r.typed();
        r.pass(COOL_MS - 1);
        assert_eq!(r.log(), ["prewarm haiku", "prewarm haiku"]);
        r.pass(1);
        assert_eq!(r.log(), ["prewarm haiku", "prewarm haiku", "drop /p"]);
    }

    #[test]
    fn warms_again_on_the_next_keystroke_after_a_drop() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        r.typed();
        r.pass(COOL_MS);
        r.typed();
        assert_eq!(r.log(), ["prewarm haiku", "drop /p", "prewarm haiku"]);
    }

    #[test]
    fn holds_through_dictation_and_starts_the_minute_once_it_ends() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        r.dictating(true);
        r.pass(5 * REFRESH_MS);
        assert_eq!(r.log(), vec!["prewarm haiku"; 6]);
        r.dictating(false);
        r.pass(COOL_MS);
        assert_eq!(r.log().last().map(String::as_str), Some("drop /p"));
    }

    #[test]
    fn never_warms_from_a_pick_change_but_moves_a_warm_agent_onto_it() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        r.picks(Some(on("opus")));
        assert!(r.asked.is_empty());
        r.typed();
        r.picks(Some(on("sonnet")));
        assert_eq!(r.log(), ["prewarm opus", "prewarm sonnet"]);
    }

    #[test]
    fn a_worktree_asks_for_the_fetch_while_the_reader_types_and_has_nothing_to_drop() {
        let mut r = run();
        r.picks(Some(tree()));
        assert!(r.asked.is_empty());
        r.typed();
        assert_eq!(r.asked, [Ask::Agent(tree())]);
        r.pass(COOL_MS);
        assert_eq!(r.asked.len(), 1);
    }

    #[test]
    fn drops_the_agent_held_for_a_thread_once_a_worktree_is_picked_and_fetches() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        r.typed();
        r.picks(Some(tree()));
        assert_eq!(r.log(), ["prewarm haiku", "drop /p", "prewarm haiku"]);
        assert_eq!(r.asked.last(), Some(&Ask::Agent(tree())));
    }

    #[test]
    fn a_sandbox_warms_itself_and_drops_two_minutes_after_the_last_keystroke() {
        let mut r = run();
        r.picks(Some(sandbox("large")));
        assert!(r.asked.is_empty());
        r.typed();
        assert_eq!(r.log(), ["machine large haiku"]);
        r.pass(MACHINE_COOL_MS - 1);
        assert_eq!(r.asked.len(), 1);
        r.pass(1);
        assert_eq!(r.log(), ["machine large haiku", "drop machine"]);
    }

    #[test]
    fn starts_at_once_when_a_sandbox_is_picked_after_typing_and_drops_the_agent_here() {
        let mut r = run();
        r.typed();
        r.picks(Some(sandbox("large")));
        assert_eq!(r.log(), ["machine large haiku"]);

        let mut r = run();
        r.picks(Some(on("haiku")));
        r.typed();
        r.picks(Some(sandbox("large")));
        assert_eq!(r.log(), ["prewarm haiku", "drop /p", "machine large haiku"]);
    }

    #[test]
    fn holds_a_sandbox_picked_after_typing_for_two_minutes_from_the_keystroke() {
        let mut r = run();
        r.picks(Some(on("haiku")));
        r.typed();
        r.pass(50_000);
        r.picks(Some(sandbox("large")));
        r.pass(COOL_MS);
        assert_eq!(r.log()[2..], ["machine large haiku"]);
        r.pass(MACHINE_COOL_MS - 50_000 - COOL_MS);
        assert_eq!(r.log()[2..], ["machine large haiku", "drop machine"]);
    }

    #[test]
    fn waits_for_typing_when_a_sandbox_was_picked_long_after_the_last_keystroke() {
        let mut r = run();
        r.typed();
        r.pass(MACHINE_COOL_MS);
        r.picks(Some(sandbox("large")));
        assert!(r.asked.is_empty());
    }

    #[test]
    fn drops_the_sandbox_for_another_size_and_moves_its_agent_onto_new_picks() {
        let mut r = run();
        r.picks(Some(sandbox("large")));
        r.typed();
        let mut sonnet = sandbox("large");
        sonnet.picks.model = model_id("sonnet");
        r.picks(Some(sonnet));
        assert_eq!(r.log(), ["machine large haiku", "machine large sonnet"]);
        r.picks(Some(sandbox("xlarge")));
        assert_eq!(r.log()[2..], ["drop machine", "machine xlarge haiku"]);
        r.picks(Some(on("haiku")));
        assert_eq!(r.asked.last(), Some(&Ask::DropMachine));
    }

    #[test]
    fn moves_to_another_project_picked_after_typing_with_no_keystroke_after() {
        let mut r = run();
        r.picks(Some(sandbox("large")));
        r.typed();
        let mut other = sandbox("small");
        other.cwd = "/q".into();
        other.machine.as_mut().unwrap().cwd = "/q".into();
        r.picks(Some(other));
        assert_eq!(r.log(), ["machine large haiku", "drop machine", "machine small haiku"]);
        r.pass(MACHINE_COOL_MS);
        assert_eq!(r.asked.last(), Some(&Ask::DropMachine));
    }

    #[test]
    fn leaves_a_sandbox_the_send_took_alone() {
        let mut r = run();
        r.picks(Some(sandbox("large")));
        r.typed();
        r.warm.took_machine();
        r.pass(MACHINE_COOL_MS * 2);
        assert_eq!(r.log(), ["machine large haiku"]);
    }

    #[test]
    fn does_nothing_outside_the_new_task_composer() {
        let mut r = run();
        r.typed();
        r.dictating(true);
        r.pass(COOL_MS * 2);
        assert!(r.asked.is_empty());
    }
}
