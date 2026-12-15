//! Claude Code's "no visible output" nudge, and the repeat it draws.
//!
//! When a turn's last model call writes no text, the CLI asks once more
//! ("[Your previous response had no visible output…]", a `user` line flagged
//! `isSynthetic`). It judges that call alone, not the turn: a turn that
//! replied and then ran one more tool (`dray ask`, a Bash command) ends on a
//! call with nothing in it, and the model, told to say something, wrote its
//! reply out again. Nothing on the CLI's side tells the two cases apart
//! (`CLAUDE_CODE_TERMINAL_MCP_TOOLS` names tools, not "already replied"), so
//! the mapper drops what the nudge draws when it only repeats this turn's
//! reply. New words after a nudge still show: a turn whose only text was "Let
//! me check" gets its answer that way.

/// The start of every nudge for a textless call; the subagent-warning one
/// carries more after a comma.
const NUDGE: &str = "[Your previous response had no visible output";

/// Share of a reply's distinct words already said this turn at which it is
/// a repeat, so a lightly reworded one still counts.
const SAID_ALREADY: f64 = 0.8;

/// One turn's main-thread replies and whether the CLI nudged after them.
#[derive(Default)]
pub struct Turn {
    shown: Vec<String>,
    nudged: bool,
    dropped: bool,
}

impl Turn {
    /// Forgets the turn: a new one opened, or this one closed.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Notes a synthetic `user` line's text. A nudge counts only once the turn
    /// has shown a reply; before that it is the CLI rightly asking for one.
    pub fn note_synthetic(&mut self, text: &str) {
        if text.trim_start().starts_with(NUDGE) && !self.shown.is_empty() {
            self.nudged = true;
        }
    }

    /// Whether main-thread stream frames are held back. After a nudge the
    /// reply is judged whole on its commit, so a repeat never flashes as a
    /// preview first.
    pub fn holds_stream(&self) -> bool {
        self.nudged
    }

    /// Whether a main-thread reply is drawn, recording it when it is.
    pub fn keep(&mut self, text: &str) -> bool {
        if self.nudged && repeats(text, &self.shown) {
            self.dropped = true;
            return false;
        }
        if crate::events::has_text(text) {
            self.shown.push(text.to_string());
        }
        true
    }

    /// The turn's last drawn reply, where a repeat was dropped: the `result`
    /// line's text is the repeat, and reports and notices should quote what
    /// the reader saw.
    pub fn final_text(&self) -> Option<&str> {
        self.dropped.then(|| self.shown.last().map(String::as_str)).flatten()
    }
}

/// Whether `text` only says again what `shown` said: a piece of a reply, a
/// reply with a little added, or mostly the same words reworded.
fn repeats(text: &str, shown: &[String]) -> bool {
    let new = words(text);
    if new.is_empty() {
        return shown.iter().any(|s| s.trim() == text.trim());
    }
    let said: Vec<Vec<String>> = shown.iter().map(|s| words(s)).collect();
    let within = |outer: &[String], inner: &[String]| outer.windows(inner.len()).any(|w| w == inner);
    if said.iter().any(|s| within(s, &new) || (!s.is_empty() && s.len() * 2 >= new.len() && within(&new, s))) {
        return true;
    }
    let mut distinct = new.clone();
    distinct.sort();
    distinct.dedup();
    let known = distinct.iter().filter(|w| said.iter().any(|s| s.contains(w))).count();
    known as f64 >= SAID_ALREADY * distinct.len() as f64
}

/// `text`'s words, lowercased, punctuation and markdown left out.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: &str = "[Your previous response had no visible output. Please continue and produce a user-visible response.]";

    fn shown(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn a_reply_said_again_is_a_repeat() {
        let said = shown(&["2 + 2 is 4."]);
        assert!(repeats("2 + 2 is 4.", &said));
        assert!(repeats("**2 + 2 is 4**", &said), "markdown changes nothing");
        assert!(repeats("2 + 2 is 4. Ran date as asked.", &said), "mostly the reply, a little added");

        let long = shown(&["The deploy failed on the migration step. Want me to roll it back or retry with the lock released?"]);
        assert!(repeats("Want me to roll it back or retry with the lock released?", &long), "a piece of it");
        assert!(
            repeats("The migration step failed the deploy. Should I roll it back, or retry with the lock released?", &long),
            "reworded",
        );
    }

    #[test]
    fn new_words_are_not_a_repeat() {
        let preamble = shown(&["Let me check the build logs."]);
        assert!(!repeats("The build failed at the lint step: an unused import in app.ts.", &preamble));
        let short = shown(&["Done."]);
        assert!(!repeats("Done. The PR is up, and two tests needed fixing first: auth and upload.", &short));
        assert!(!repeats("", &short));
    }

    #[test]
    fn only_a_nudge_after_a_reply_drops_anything() {
        let mut turn = Turn::default();
        turn.note_synthetic(ASKED);
        assert!(!turn.holds_stream(), "nothing shown yet: the nudge rightly asks for a reply");
        assert!(turn.keep("Here is the answer."));

        turn.note_synthetic("Some other synthetic line");
        assert!(!turn.holds_stream());
        assert!(turn.keep("Here is the answer."), "no nudge, no judging");
        assert_eq!(turn.final_text(), None);

        turn.note_synthetic(ASKED);
        assert!(turn.holds_stream());
        assert!(!turn.keep("Here is the answer."));
        assert_eq!(turn.final_text(), Some("Here is the answer."));
        assert!(turn.keep("Also, the cache is stale and needs a purge before release."));

        turn.reset();
        assert!(!turn.holds_stream() && turn.final_text().is_none());
    }

    #[test]
    fn the_subagent_warning_nudge_counts_but_its_news_shows() {
        let mut turn = Turn::default();
        assert!(turn.keep("Started the review."));
        turn.note_synthetic("[Your previous response had no visible output, and a result above came with a warning about a subagent's work. Tell the user in a sentence what the warning says and what you make of it.]");
        assert!(turn.holds_stream());
        assert!(turn.keep("The reviewer hit its token limit before reading the tests, so its pass is partial."));
    }
}
