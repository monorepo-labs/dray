//! An agent and `gh`, both required: nothing in Dray runs without an agent, and
//! pull requests, issues and the bot's view of GitHub all go through `gh`. So
//! there is no skip (`Setup` in `Onboarding.tsx`).

use rune::{
    Beat, Color, Cursor, Curve, Easing, El, Icon, LoopSpec, Sequence, Span, TextStyle, Tx, col, el, icon, rich, row,
    text,
};
use ui_base::App;
use ui_base::kit::brand_cards;
use ui_icons::{AgentIcon, dray};

use crate::agents::{self, State};
use crate::welcome::Rise;
use crate::{github, method};

/// Tailwind's `transition-colors`.
const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));
const CARD: u32 = 0x1c1c1c;
const CARD_LIT: u32 = 0x242424;

/// The page's side margins, and how wide the cards ever get.
const MARGIN: f32 = 40.0;
const WIDEST: f32 = 1120.0;
const GAP: f32 = 2.0;
/// A card that holds "Antigravity" on one line between its paddings.
const NARROWEST_CARD: f32 = 138.0;
/// The shortest window two rows of full cards, and GitHub's, fit in.
const TWO_ROWS: f32 = 694.0;

/// How a card is laid out.
#[derive(Clone, Copy)]
struct Layout {
    /// A lone card in a row, icon first, for GitHub.
    wide: bool,
    /// Shorter, its text the same size, so a small window still shows them all.
    short: bool,
    live: bool,
}

/// The first card's beat of checking, then the gap between each answer.
const FIRST_REVEAL: f64 = 0.9;
const NEXT_REVEAL: f64 = 0.26;

fn white(alpha: f32) -> Color {
    Color::WHITE.alpha(alpha)
}

/// Each card reads "checking" for a beat, then its answer lands one card after
/// another, so the reader sees the machine being looked over even when every
/// answer was already in. A card still checking holds the ones after it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stagger {
    pub shown: usize,
    /// When the wait for the next card began.
    since: Option<f64>,
}

impl Stagger {
    /// How long until the next answer lands, having landed any that is due.
    /// `None` while nothing is coming.
    pub fn step(&mut self, clock: f64, states: &[State]) -> Option<f64> {
        if states.get(self.shown).is_none_or(|s| *s == State::Checking) {
            self.since = None;
            return None;
        }
        let gap = if self.shown == 0 { FIRST_REVEAL } else { NEXT_REVEAL };
        let since = *self.since.get_or_insert(clock);
        if clock - since < gap {
            return Some(gap - (clock - since));
        }
        self.shown += 1;
        self.since = None;
        self.step(clock, states)
    }

    /// `states` as the reader has been shown them so far.
    pub fn shown(&self, states: &[State]) -> Vec<State> {
        let seen = |(i, s): (usize, &State)| if i < self.shown { *s } else { State::Checking };
        states.iter().enumerate().map(seen).collect()
    }
}

/// GitHub is a card of its own rather than one of the agents, so it answers with
/// the first of them instead of waiting its turn after the last.
pub fn github_shown(shown: &[State], github: State) -> State {
    match shown.first() {
        Some(State::Checking) => State::Checking,
        _ => github,
    }
}

/// How many of `cards` share a row `width` wide: all of them where each still
/// holds its name, else half, so no name breaks mid-word.
fn columns(width: f32, cards: usize) -> usize {
    let n = cards as f32;
    if n * NARROWEST_CARD + (n - 1.0) * GAP <= width {
        cards
    } else {
        cards.div_ceil(2)
    }
}

/// The page under its titlebar, `t` seconds in.
pub fn page(app: &App, stagger: Stagger, t: f32) -> El {
    const HEADING: TextStyle = TextStyle::new(36.0, 300.0).lh(40.0).tracking(-0.03 * 36.0);
    let rows = agents::rows(app);
    let shown = stagger.shown(&rows.iter().map(|r| r.state).collect::<Vec<_>>());
    let (gh, gh_error) = github::state(app);
    let gh = github_shown(&shown, gh);

    let (said, quiet) = ("Set up an agent, one is enough, and GitHub too.", "one is enough,");
    let from = said.find(quiet).unwrap_or_default();
    let quiet = Span::new(from, from + quiet.len()).color(white(0.4));
    let heading = rich(said, vec![quiet])
        .font(HEADING)
        .color(Color::WHITE)
        .role("heading")
        .wrap();
    let width = (app.window.get().size.0 - 2.0 * MARGIN).min(WIDEST);
    let columns = columns(width, rows.len()).max(1);
    let layout = Layout {
        wide: false,
        short: columns < rows.len() && app.window.get().size.1 < TWO_ROWS,
        live: app.handle().is_some(),
    };
    let mut cards = rows.into_iter().zip(shown).map(|(row, state)| {
        let harness = row.harness;
        let mark = AgentIcon::new(harness).el(32.0, white(0.9));
        let act = move |app: &mut App, tx: &mut Tx| agents::act(app, harness, tx);
        card(&harness.wire_name(), mark, row.label, state, row.error, layout, act)
    });
    let github = card(
        "gh",
        icon(&dray::GIT_HUB, 32.0).color(white(0.9)),
        "GitHub CLI".into(),
        gh,
        gh_error,
        Layout { wide: true, ..layout },
        github::act,
    );
    let mut grid = col().w_full().gap(GAP);
    while cards.len() > 0 {
        grid = grid.child(brand_cards(cards.by_ref().take(columns).collect::<Vec<_>>()));
    }
    let cards = grid.child(github);
    let (under, foot) = if layout.short { (24.0, 24.0) } else { (40.0, 64.0) };
    let inner = col()
        .w_full()
        .max_w(WIDEST)
        .child(Rise::at(t, 0.0).draw(row().w_full().mb(under).child(heading.shrink())))
        .child(Rise::at(t, 0.08).draw(cards));

    github::float(app);
    method::float(app);
    row().w_full().grow(1.0).center().px(MARGIN).pb(foot).child(inner)
}

fn detail(state: State) -> &'static str {
    match state {
        State::Checking => "Checking…",
        State::Ready => "Ready",
        State::SignIn => "Sign in",
        State::Install => "Install",
        State::Installing => "Installing…",
        State::Signing => "Finish signing in",
        State::Failed => "Install by hand",
    }
}

/// The gate's card, with the state in the corner where the gate puts its arrow.
fn card(
    id: &str,
    mark: El,
    label: String,
    state: State,
    error: Option<String>,
    Layout { wide, short, live }: Layout,
    act: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    const NAME: TextStyle = TextStyle::new(17.0, 400.0).lh(24.0).tracking(-0.17);
    const DETAIL: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
    let actionable = matches!(state, State::Install | State::SignIn | State::Signing | State::Failed);
    let said = detail(state);
    let ink = white(if actionable { 0.7 } else { 0.4 });
    let words = col()
        .min_w(0.0)
        .gap(2.0)
        .child(text(label.clone()).font(NAME).color(white(0.8)).wrap_anywhere())
        .child(text(said).font(DETAIL).color(ink).wrap());
    let face = if wide {
        // React asks for 96px, which its own `flex-1` then takes back.
        row()
            .items_center()
            .gap(20.0)
            .child(mark)
            .child(words.grow(1.0).flex_basis(0.0))
            .child(corner(state, live))
    } else {
        let top = row()
            .w_full()
            .items_start()
            .justify_between()
            .child(mark)
            .child(corner(state, live));
        col()
            .h(if short { 116.0 } else { 190.0 })
            .justify_between()
            .child(top)
            .child(words.w_full())
    };
    let face = face
        .w_full()
        .px(24.0)
        .py(if short { 16.0 } else { 24.0 })
        .fill(Color::srgb(CARD));
    let card = el()
        .key(format!("setup/{id}"))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .label(format!("{label}, {said}"));
    let card = if wide { card.w_full() } else { card };
    if !actionable {
        return card.role("group").child(face);
    }
    let card = match error.filter(|_| state == State::Failed) {
        Some(error) => card.help(error),
        None => card,
    };
    card.role("button")
        .cursor(Cursor::Pointer)
        .hover_group()
        .hover_motion(FADE, FADE)
        .focus_ring(1.0, 0.0, white(0.4))
        .on_press(act)
        .child(face.group_fill(Color::srgb(CARD_LIT)))
}

/// A tick for ready, a spinner while something runs, the gate's arrow on a card
/// that does something.
fn corner(state: State, live: bool) -> El {
    /// `animate-in fade-in zoom-in-50 duration-300`.
    static LAND: [Beat; 2] = [
        Beat::new(0.0)
            .opacity(0.0)
            .scale(0.5)
            .easing(Easing::cubic(0.25, 0.1, 0.25, 1.0)),
        Beat::new(0.3),
    ];
    match state {
        State::Ready => {
            let tick = icon(&TICK, 18.0).key("tick").color(white(0.9));
            // A snapshot's clock stands still, so there it has landed already.
            if live {
                tick.sequence(Sequence::new(&LAND)).animated_changes()
            } else {
                tick
            }
        }
        State::Checking | State::Installing | State::Signing => el()
            .key("spinner")
            .size(20.0, 20.0)
            .shrink_by(0.0)
            .child(icon(&RING, 20.0).color(white(0.2)).absolute(0.0, 0.0))
            .child(
                icon(&ARC, 20.0)
                    .color(white(0.9))
                    .absolute(0.0, 0.0)
                    .looping(LoopSpec::rotation(1.0).essential(true)),
            ),
        State::Install | State::SignIn | State::Failed => icon(&ARROW, 16.0).color(white(0.4)),
    }
}

static TICK: Icon = Icon::svg(
    "onboarding-tick",
    r##"<svg viewBox="0 0 24 24"><path d="M4.5 12.5 9.5 17.5 19.5 6.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
);
static RING: Icon = Icon::svg(
    "onboarding-ring",
    r##"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/></svg>"##,
);
static ARC: Icon = Icon::svg(
    "onboarding-arc",
    r##"<svg viewBox="0 0 24 24"><path d="M21 12a9 9 0 0 0-9-9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square"/></svg>"##,
);
static ARROW: Icon = Icon::svg(
    "onboarding-arrow",
    r##"<svg viewBox="0 0 24 24"><path d="M7 17 17 7M7 7h10v10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
);

#[cfg(test)]
mod tests {
    use super::*;

    const IN: State = State::Ready;
    const WAIT: State = State::Checking;

    #[test]
    fn answers_land_one_after_another_even_where_all_were_in() {
        let (mut stagger, states) = (Stagger::default(), [IN; 3]);
        assert_eq!(stagger.step(10.0, &states), Some(0.9));
        assert_eq!(stagger.shown(&states), [WAIT; 3]);
        assert_eq!(stagger.step(10.9, &states), Some(0.26));
        assert_eq!(stagger.shown(&states), [IN, WAIT, WAIT]);
        stagger.step(11.2, &states);
        assert_eq!(stagger.step(11.5, &states), None);
        assert_eq!(stagger.shown(&states), [IN; 3]);
    }

    #[test]
    fn a_card_still_checking_holds_the_ones_after_it() {
        let mut stagger = Stagger::default();
        assert_eq!(stagger.step(0.0, &[WAIT, IN]), None);
        // Its beat of checking starts once it has its answer.
        assert_eq!(stagger.step(5.0, &[IN, IN]), Some(0.9));
        stagger.step(6.0, &[IN, WAIT]);
        assert_eq!(stagger.shown(&[IN, WAIT]), [IN, WAIT]);
        assert_eq!(stagger.step(7.0, &[IN, WAIT]), None);
        assert_eq!(stagger.step(8.0, &[IN, IN]), Some(0.26));
    }

    #[test]
    fn cards_share_one_row_only_where_their_names_fit() {
        // The window as it opens, then at its narrowest.
        assert_eq!(columns(1120.0, 8), 8);
        assert_eq!(columns(640.0, 8), 4);
        // Windows has no fx.
        assert_eq!(columns(640.0, 7), 4);
        assert_eq!(columns(1000.0, 7), 7);
    }

    #[test]
    fn github_answers_with_the_first_agent() {
        assert_eq!(github_shown(&[WAIT, WAIT], IN), WAIT);
        assert_eq!(github_shown(&[IN, WAIT], IN), IN);
        assert_eq!(github_shown(&[IN, WAIT], WAIT), WAIT);
    }
}
