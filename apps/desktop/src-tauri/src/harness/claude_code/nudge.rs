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
//! reply word for word. Any new word after a nudge still shows: a turn whose
//! only text was "Let me check" gets its answer that way, and a correction
//! is never mistaken for a repeat.

/// The start of every nudge for a textless call; the subagent-warning one
/// carries more after a comma.
const NUDGE: &str = "[Your previous response had no visible output";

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

/// Whether every word of `text`, in order, was already shown this turn: the
/// whole reply again or a run of it. Anything less strict can hide news — a
/// lone "not" turns "is ready" into its opposite — so a reworded repeat
/// still shows.
fn repeats(text: &str, shown: &[String]) -> bool {
    let new = words(text);
    if new.is_empty() {
        return shown.iter().any(|s| s.trim() == text.trim());
    }
    let said: Vec<String> = shown.iter().flat_map(|s| words(s)).collect();
    said.windows(new.len()).any(|w| w == new.as_slice())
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

        let long = shown(&["The deploy failed on the migration step. Want me to roll it back or retry with the lock released?"]);
        assert!(repeats("Want me to roll it back or retry with the lock released?", &long), "a piece of it");
        let two = shown(&["Tests pass.", "The PR is up."]);
        assert!(repeats("Tests pass. The PR is up.", &two), "both of the turn's replies at once");
    }

    #[test]
    fn new_words_are_not_a_repeat() {
        let ready = shown(&["The deployment is ready."]);
        assert!(!repeats("The deployment is not ready.", &ready), "a correction shows");
        assert!(!repeats("The deployment is ready. Actually, no: the health check fails.", &ready));
        assert!(!repeats("Ready: the deployment is.", &ready), "words out of order are not the reply");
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
