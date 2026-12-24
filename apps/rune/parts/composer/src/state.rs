//! What each composer holds, and which of them is on screen (`useDraft.ts`,
//! and the effects of `ChatInput.tsx` that follow the selection).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::Tx;
use ui_base::cloud::join_draft;
use ui_base::dray_core::attachments::Attachment;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::harness::claude_code::commands::SlashCommand;
use ui_base::kit::Typing as Notes;
use ui_base::store::place::is_stand_in;
use ui_base::{Action, App, Page, Start, Typing, View, json};
use ui_editor::{Editor, Parse};
use ui_text::slash::inline_names;

use crate::{fit, parse, picks};

/// Whose composer: a session's id, an open draft's key, or the new task's own
/// for `None`.
pub type Key = Option<String>;

#[derive(Default)]
pub struct State {
    /// Unsent text. A composer with none has no entry. Not kept over a restart:
    /// a draft is what the reader was in the middle of saying.
    texts: HashMap<Key, String>,
    pub shown: Option<Shown>,
    /// What went wrong with the last send, stop or take-back, over the box.
    pub error: Option<String>,
    /// Moves as the reader goes elsewhere, so what a slow send comes back to
    /// can tell whether they are still where they made it.
    pub moves: u64,
    notes: Notes,
    commands: HashMap<(Harness, String), Rc<Vec<SlashCommand>>>,
    asked: HashSet<(Harness, String)>,
    /// What each prompt waiting on a turn was sent with, for one taken back.
    pub queued_files: HashMap<String, Vec<Attachment>>,
    /// The row the text and the controls share, and the controls.
    pub row: f32,
    pub controls: f32,
    /// A machine whose `gh` is being installed, and why the last one failed.
    pub installing: bool,
    pub install_failed: Option<String>,
    /// The pick that stands for a machine without the project, once asked about.
    pub attaching: Option<String>,
    /// The composer's page is up, so coming back to one gives it the caret.
    up: bool,
}

/// The composer on screen. Its undo is its own: kept over a move to another
/// session, ⌘Z there would bring back the text of the one left.
pub struct Shown {
    pub key: Key,
    pub editor: Editor,
    /// The text has the card's whole width, and the controls their own line.
    pub stacked: bool,
    parsed: parse::Version,
}

pub fn state(app: &mut App) -> &mut State {
    app.part_mut::<State>()
}

pub fn of(app: &App) -> Option<&State> {
    app.part::<State>()
}

/// The box's key in the tree.
pub fn field(key: &Key) -> String {
    format!("composer-{}", key.as_deref().unwrap_or("new"))
}

/// The composer the page up now shows, whether or not its tab is the one drawn.
pub fn current(app: &App) -> Option<Key> {
    match app.nav.page {
        Page::NewTask => Some(app.part::<Start>().and_then(Start::composer_key)),
        Page::Task => app.nav.session.clone().map(Some),
        _ => None,
    }
}

/// Whether that composer is drawn: Settings covers it, another tab replaces it.
pub fn visible(app: &App) -> bool {
    !app.nav.settings_open() && (app.nav.page == Page::NewTask || app.nav.view == View::Chat)
}

pub fn text<'a>(app: &'a App, key: &Key) -> &'a str {
    of(app).and_then(|s| s.texts.get(key)).map_or("", String::as_str)
}

pub fn editor<'a>(app: &'a mut App, key: &Key) -> Option<&'a mut Editor> {
    let shown = state(app).shown.as_mut()?;
    (shown.key == *key).then_some(&mut shown.editor)
}

fn hold(app: &mut App, key: &Key, text: &str) {
    let texts = &mut state(app).texts;
    if text.is_empty() {
        texts.remove(key);
    } else {
        texts.insert(key.clone(), text.into());
    }
}

/// Follows the page: another composer coming on screen gets a box of its own,
/// with its draft, the caret after it, and the keyboard. Whether anything moved.
pub fn sync(app: &mut App, tx: &mut Tx) -> bool {
    let Some(key) = current(app) else {
        let state = state(app);
        let left = state.shown.take().is_some();
        if left {
            state.moves += 1;
            state.error = None;
        }
        return left;
    };
    let up = visible(app);
    let came_up = std::mem::replace(&mut state(app).up, up) != up && up;
    if state(app).shown.as_ref().is_some_and(|s| s.key == key) {
        if came_up {
            focus(app, tx);
        }
        return reparse(app);
    }
    show(app, key, tx);
    let state = state(app);
    state.moves += 1;
    state.error = None;
    true
}

fn show(app: &mut App, key: Key, tx: &mut Tx) {
    let (parsed, parse) = parse::parser(app, &key);
    let editor = Editor::with(parse, text(app, &key));
    state(app).shown = Some(Shown {
        key,
        editor,
        stacked: false,
        parsed,
    });
    fit::again(app);
    if visible(app) {
        focus(app, tx);
    }
    ask_commands(app);
    tell(app, tx);
}

/// [`sync`] at once, for a send that moved the page itself: no move of the
/// reader's, and the error it may bring back stays.
pub fn arrive(app: &mut App, tx: &mut Tx) {
    let shown = state(app).shown.as_ref().map(|s| s.key.clone());
    if let Some(key) = current(app).filter(|key| shown.as_ref() != Some(key)) {
        show(app, key, tx);
    }
}

/// Clears a composer that was sent from, on screen or not.
pub fn emptied(app: &mut App, key: &Key, tx: &mut Tx) {
    hold(app, key, "");
    if let Some(editor) = editor(app, key) {
        editor.set("", 0);
        tell(app, tx);
    }
}

/// Puts the caret back where it was in the box on screen.
pub fn focus(app: &mut App, tx: &mut Tx) {
    if let Some(shown) = &mut state(app).shown {
        shown.editor.focus(&field(&shown.key), tx);
    }
}

/// Reads the draft again where what its tags are read against has moved.
fn reparse(app: &mut App) -> bool {
    let Some(shown) = of(app).and_then(|s| s.shown.as_ref()) else {
        return false;
    };
    let key = shown.key.clone();
    if parse::version(app, &key) == shown.parsed {
        return false;
    }
    let (parsed, parse) = parse::parser(app, &key);
    ask_commands(app);
    if let Some(shown) = &mut state(app).shown {
        shown.parsed = parsed;
        shown.editor.set_parse(parse);
    }
    true
}

/// The draft or the caret moved in the box on screen: the menus over it, the
/// saved draft and the warm agent all go by this.
pub fn tell(app: &mut App, tx: &mut Tx) {
    let Some(shown) = of(app).and_then(|s| s.shown.as_ref()) else {
        return;
    };
    let (key, value, caret) = (
        shown.key.clone(),
        shown.editor.value().to_string(),
        shown.editor.caret(),
    );
    hold(app, &key, &value);
    fit::again(app);
    let typing = Typing {
        cwd: aimed(app, &key),
        harness: Some(harness(app, &key)),
        session: key,
        text: value,
        caret,
    };
    app.act(Action::Typed(typing), tx);
}

/// The reader typed: a chat's server hears of it, now and then.
pub fn typed(app: &mut App, tx: &mut Tx) {
    note(app);
    tell(app, tx);
}

pub fn note(app: &mut App) {
    let Some(Some(id)) = current(app).filter(|_| app.nav.page == Page::Task) else {
        return;
    };
    if state(app).notes.due(&id, std::time::Instant::now()) {
        app.send("note_typing", json!({ "sessionId": id }));
    }
}

/// Puts `text` in a composer, on screen or not, and tells everyone who follows it.
pub fn write(app: &mut App, key: &Key, text: String, tx: &mut Tx) {
    let compose = Action::Compose {
        session: key.clone(),
        caret: text.len(),
        text,
    };
    app.act(compose, tx);
}

/// [`Action::Compose`], this part's side of it.
pub fn composed(app: &mut App, key: &Key, text: &str, caret: usize, tx: &mut Tx) {
    hold(app, key, text);
    let Some(editor) = editor(app, key) else { return };
    // Before the text: a tag the caret lands in is open only in a box with focus.
    if tx.text_focused() || editor.focused() {
        editor.focus(&field(key), tx);
    }
    editor.set(text, caret);
    editor.reveal(&field(key), tx);
    tell(app, tx);
}

/// Dictated text at the end of a draft, a space between.
pub fn append(app: &mut App, key: &Key, more: &str, tx: &mut Tx) {
    if let Some(next) = appended(text(app, key), more) {
        write(app, key, next, tx);
    }
}

fn appended(there: &str, more: &str) -> Option<String> {
    let more = more.trim();
    if more.is_empty() {
        return None;
    }
    let join = if there.is_empty() || there.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    Some(format!("{there}{join}{more}"))
}

/// New words where the old ones last stand, or after the draft where the reader
/// edited them away.
pub fn replace(app: &mut App, key: &Key, old: &str, new: &str, tx: &mut Tx) {
    if let Some(next) = replaced(text(app, key), old, new) {
        write(app, key, next, tx);
    }
}

fn replaced(there: &str, old: &str, new: &str) -> Option<String> {
    match there.rfind(old).filter(|_| !old.is_empty()) {
        Some(at) => Some(format!("{}{}{}", &there[..at], new.trim(), &there[at + old.len()..])),
        None => appended(there, new),
    }
}

/// Text at the caret of the box on screen.
pub fn insert(app: &mut App, text: &str, tx: &mut Tx) {
    if let Some(key) = current(app) {
        focus(app, tx);
        pasted(app, &key, text.into(), tx);
    }
}

/// Pasted words that were no files after all, which may land after the reader left.
pub fn pasted(app: &mut App, key: &Key, words: String, tx: &mut Tx) {
    let Some(editor) = editor(app, key) else {
        let next = format!("{}{words}", text(app, key));
        return hold(app, key, &next);
    };
    editor.insert(&words);
    editor.reveal(&field(key), tx);
    typed(app, tx);
}

/// Prompts an earlier run was holding for a machine to wake or be made: each
/// goes back in the box it was sent from, for the reader to send again.
pub fn hold_back(app: &mut App) {
    for held in app.cloud.take_held() {
        let next = join_draft(text(app, &held.key), &held.message);
        hold(app, &held.key, &next);
    }
}

/// Words joined onto the new task's draft, for a reader who has gone elsewhere.
pub fn words_back(app: &mut App, words: &str, tx: &mut Tx) {
    let next = join_draft(text(app, &None), words);
    write(app, &None, next, tx);
}

/// Where a composer's agent runs, or the new task's pick, which may stand for
/// no project or for a machine without it.
pub fn aimed(app: &App, key: &Key) -> Option<String> {
    let session = key.as_deref().and_then(|id| app.store.session(id));
    match session {
        Some(session) => Some(session.cwd.clone()),
        None => app.part::<Start>()?.project.clone(),
    }
}

/// [`aimed`], where that is a folder.
pub fn cwd(app: &App, key: &Key) -> Option<String> {
    aimed(app, key).filter(|path| !is_stand_in(path))
}

pub fn harness(app: &App, key: &Key) -> Harness {
    match key.as_deref().filter(|id| app.store.session(id).is_some()) {
        Some(id) => app.harness(Some(id)),
        None => picks::harness(app),
    }
}

/// The commands a `/` past the start of the text may name: Claude Code's alone.
pub fn commands(app: &App, key: &Key) -> HashSet<String> {
    let harness = harness(app, key);
    let held = cwd(app, key).and_then(|cwd| of(app)?.commands.get(&(harness, cwd)));
    held.map_or_else(HashSet::new, |all| inline_names(all, Some(harness)))
}

fn ask_commands(app: &mut App) {
    let Some(key) = current(app) else { return };
    let harness = harness(app, &key);
    let Some(cwd) = cwd(app, &key).filter(|_| harness == Harness::ClaudeCode) else {
        return;
    };
    if !state(app).asked.insert((harness, cwd.clone())) {
        return;
    }
    let args = json!({ "cwd": cwd, "harness": harness });
    app.call("list_slash_commands", args, move |app, reply, _| {
        let state = state(app);
        match reply
            .ok()
            .and_then(|r| serde_json::from_value::<Vec<SlashCommand>>(r).ok())
        {
            Some(all) => drop(state.commands.insert((harness, cwd), Rc::new(all))),
            // Asked again the next time this folder comes up.
            None => drop(state.asked.remove(&(harness, cwd))),
        }
        reparse(app);
    });
}

/// A parser for a box drawn before [`sync`] has made one, as in a snapshot.
pub fn plain(app: &App, key: &Key) -> Parse {
    parse::parser(app, key).1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `useDraft.test.ts`, case for case.
    #[test]
    fn dictated_text_goes_on_the_end_of_a_draft() {
        let on = |there: &str, more: &str| appended(there, more).unwrap_or(there.into());
        assert_eq!(on("", "open the changes panel"), "open the changes panel");
        assert_eq!(
            on("first sentence.", "second sentence."),
            "first sentence. second sentence."
        );
        assert_eq!(on("look at", "the parser"), "look at the parser");
        assert_eq!(on("first line\n", "second line"), "first line\nsecond line");
        assert_eq!(appended("kept", ""), None);
        assert_eq!(appended("kept", "   \n "), None);
        assert_eq!(on("", "  padded on both sides  "), "padded on both sides");
    }

    #[test]
    fn a_second_reading_takes_the_place_of_the_first() {
        let there = "Fix this. the red balloon flotted away. Thanks";
        let next = replaced(there, "the red balloon flotted away.", "the red balloon floated away.");
        assert_eq!(next.unwrap(), "Fix this. the red balloon floated away. Thanks");
        assert_eq!(replaced("yes. yes.", "yes.", "no.").unwrap(), "yes. no.");
        assert_eq!(
            replaced("edited since", "the old words", "new words").unwrap(),
            "edited since new words"
        );
        assert_eq!(replaced("kept", "", "more").unwrap(), "kept more");
    }
}
