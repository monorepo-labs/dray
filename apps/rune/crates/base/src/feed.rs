//! The Feed's switch, in Settings › Labs. Off until the reader turns it on, and
//! off, nothing of the Feed is in the app.

use dray_core::analytics::FeedKept;
use rune::Tx;
use serde_json::Value;

use crate::{Action, App, Page, Prefs, Report};

const ON: &str = "dray.feed";
/// When it was turned on, in milliseconds.
const SINCE: &str = "dray.feedSince";

pub(crate) fn on(prefs: &Prefs) -> bool {
    prefs.bool(ON).unwrap_or(false)
}

impl App {
    /// Whether the reader has the Feed on.
    pub fn feed_on(&self) -> bool {
        on(&self.prefs)
    }

    /// Turns the Feed on or off, at once. Off with it open lands on the page the
    /// app opens on without it.
    pub fn turn_feed(&mut self, to: bool, tx: &mut Tx) {
        if to == self.feed_on() {
            return;
        }
        let since = self.prefs.read::<i64>(SINCE).unwrap_or(self.now);
        self.prefs.set(ON, to);
        self.prefs.set(SINCE, if to { self.now.into() } else { Value::Null });
        self.rebind();
        self.act(Action::FeedTurned(to), tx);
        if !to && self.nav.page == Page::Feed {
            self.nav.page = Page::NewTask;
        }
        self.report(Report::FeedTurned(
            (!to).then(|| FeedKept::of(self.now.saturating_sub(since))),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Part, Shortcut, chord};

    #[derive(Default)]
    struct Told(Vec<Action>);

    struct Ear;

    impl Part for Ear {
        fn id(&self) -> &'static str {
            "ear"
        }

        fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
            app.part_mut::<Told>().0.push(action.clone());
            false
        }
    }

    fn turn(app: &mut App, to: bool) -> Vec<Action> {
        app.turn_feed(to, &mut Tx::default());
        std::mem::take(&mut app.part_mut::<Told>().0)
    }

    /// The app as it starts again on what was saved.
    fn again(app: &App) -> App {
        App::saved(&[], app.prefs.clone())
    }

    #[test]
    fn it_is_off_until_turned_on_and_stays_as_left() {
        let mut app = App::with_parts(&[&Ear]);
        assert!(!app.feed_on() && !again(&app).feed_on());
        turn(&mut app, true);
        assert!(app.feed_on() && again(&app).feed_on());
        turn(&mut app, false);
        assert!(!app.feed_on() && !again(&app).feed_on());
    }

    #[test]
    fn it_is_counted_only_as_it_moves_and_off_says_for_how_long() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let mut app = App::with_parts(&[&Ear]);
        assert_eq!(turn(&mut app, false), []);
        let on = [Action::FeedTurned(true), Action::Report(Report::FeedTurned(None))];
        assert_eq!(turn(&mut app, true), on);
        assert_eq!(turn(&mut app, true), []);
        app.now += 4 * DAY;
        let off = Action::Report(Report::FeedTurned(Some(FeedKept::Week)));
        assert_eq!(turn(&mut app, false), [Action::FeedTurned(false), off]);
        turn(&mut app, true);
        app.now += DAY / 2;
        let off = Action::Report(Report::FeedTurned(Some(FeedKept::UnderDay)));
        assert_eq!(turn(&mut app, false)[1], off, "counted from the last time it went on");
    }

    #[test]
    fn turned_off_while_it_is_up_the_page_is_the_new_tasks() {
        for (page, after) in [(Page::Feed, Page::NewTask), (Page::Issues, Page::Issues)] {
            let mut app = App::with_parts(&[&Ear]);
            turn(&mut app, true);
            app.nav.page = page;
            app.nav.settings = Some("labs");
            turn(&mut app, false);
            assert_eq!((app.nav.page, app.nav.settings), (after, Some("labs")));
        }
    }

    #[test]
    fn its_chord_is_free_while_it_is_off() {
        let mut app = App::with_parts(&[]);
        let j = Shortcut::FeedOpen.default_chord();
        assert!(!app.offers(Shortcut::FeedOpen) && chord(&app, Shortcut::FeedOpen).is_none());
        assert_eq!(app.holder_of(&j, None), None);
        turn(&mut app, true);
        assert!(app.offers(Shortcut::FeedOpen));
        assert_eq!(app.holder_of(&j, None), Some(Shortcut::FeedOpen));
    }

    #[test]
    fn a_chord_the_reader_took_meanwhile_stays_theirs() {
        let mut app = App::with_parts(&[]);
        let j = Shortcut::FeedOpen.default_chord();
        app.set_chord(Shortcut::Search, j.clone());
        turn(&mut app, true);
        assert_eq!(chord(&app, Shortcut::FeedOpen), None);
        assert_eq!(app.holder_of(&j, None), Some(Shortcut::Search));
    }
}
