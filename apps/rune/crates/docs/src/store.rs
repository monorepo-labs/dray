use std::borrow::Cow;
use std::collections::HashMap;

use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use ui_base::{Action, App, Page, PanelTab, Reply, error_text};

use crate::editing::field_key;

/// Per doc, not one setting for the panel: flipping one file into edit mode
/// says nothing about the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    View,
    Edit,
}

#[derive(Clone)]
#[expect(clippy::large_enum_variant, reason = "a handful are ever open")]
pub enum Body {
    Loading,
    Failed(String),
    Ready(Ready),
}

#[derive(Clone, Default)]
pub struct Ready {
    /// The text the draft was made from, and what the next save compares against.
    pub base: String,
    pub edit: TextEdit,
    /// The file changed on disk under a dirty draft. A clean doc takes the new text instead.
    pub stale: bool,
    pub saving: bool,
    /// Why the last write, or a re-read the reader asked for, failed.
    pub save_error: Option<String>,
}

impl Ready {
    pub fn new(text: impl Into<String>) -> Ready {
        let base = text.into();
        let mut edit = TextEdit::new(base.clone());
        edit.set_caret(0);
        Ready {
            base,
            edit,
            ..Ready::default()
        }
    }

    /// The draft as it reads on screen, with what an input method is composing in
    /// place. A browser's text box holds that as its value; Rune keeps it apart
    /// until it is committed.
    pub fn draft(&self) -> Cow<'_, str> {
        let text = &self.edit.text;
        match self.edit.preedit() {
            Some((composed, _)) => {
                let (from, to) = self.edit.range();
                Cow::Owned(format!("{}{composed}{}", &text[..from], &text[to..]))
            }
            None => Cow::Borrowed(text),
        }
    }

    fn adopt(&mut self, text: &str) {
        self.base = text.into();
        if self.draft() != text {
            // The caret goes to the end, where a browser puts it when a text box's value is set.
            self.edit.replace_text(text);
            self.edit.set_caret(text.len());
        }
        self.stale = false;
    }

    /// The file, read again. A clean doc takes it; a dirty one keeps its draft
    /// and is flagged.
    ///
    /// `base` stays put on the stale branch. It is what the next save sends as
    /// `expect`, and moving it would turn the server's check into a silent
    /// overwrite of the write that caused this.
    pub fn take_disk(&mut self, disk: &str) {
        if disk == self.base {
            // Lowered as readily as raised: nothing else clears it, and a save is
            // refused while it stands.
            self.stale = false;
        } else if self.draft() == self.base {
            self.adopt(disk);
        } else {
            self.stale = true;
        }
    }

    /// React mounts a new text box here, so the caret and undo start over.
    fn fresh_editor(&mut self) {
        self.edit.clear_history();
        self.edit.set_caret(0);
    }
}

#[derive(Clone)]
pub struct Doc {
    pub path: String,
    pub mode: Mode,
    pub body: Body,
}

impl Doc {
    pub fn ready(&self) -> Option<&Ready> {
        match &self.body {
            Body::Ready(ready) => Some(ready),
            _ => None,
        }
    }

    pub fn name(&self) -> &str {
        file_name(&self.path)
    }

    /// Read off the text rather than kept, so a file typed back to what it said is clean.
    pub fn dirty(&self) -> bool {
        self.ready().is_some_and(|r| r.draft() != r.base)
    }

    pub fn saving(&self) -> bool {
        self.ready().is_some_and(|r| r.saving)
    }

    pub fn stale(&self) -> bool {
        self.ready().is_some_and(|r| r.stale)
    }
}

/// The last part of a path.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[derive(Default)]
struct Open {
    docs: Vec<Doc>,
    active: Option<String>,
}

/// Every open doc, by store key: a session's own id for the Docs tab,
/// [`files_key`] and [`library_key`] for the two other places one is edited.
#[derive(Default)]
struct Docs {
    stores: HashMap<String, Open>,
    /// Moves when a read or save is sent for a path and when the path closes, so
    /// a late answer neither overwrites a newer one nor brings back a closed doc.
    /// Never reset, or a doc closed and opened again could take the old answer.
    seq: HashMap<(String, String), u64>,
    /// The text last handed to each doc by [`sync_doc`].
    synced: HashMap<(String, String), String>,
    /// A Files tab whose close waits on the reader: its files key and path.
    closing: Option<(String, String)>,
    watch: Watch,
}

/// `watch_docs` replaces the whole set, so one is out at a time and the newest set follows it.
#[derive(Default)]
struct Watch {
    want: Vec<String>,
    armed: Vec<String>,
    out: bool,
}

impl Docs {
    fn find(&mut self, store: &str, path: &str) -> Option<&mut Doc> {
        self.stores.get_mut(store)?.docs.iter_mut().find(|d| d.path == path)
    }

    fn ready(&mut self, store: &str, path: &str) -> Option<&mut Ready> {
        match &mut self.find(store, path)?.body {
            Body::Ready(ready) => Some(ready),
            _ => None,
        }
    }

    fn issue(&mut self, store: &str, path: &str) -> u64 {
        let seq = self.seq.entry((store.into(), path.into())).or_default();
        *seq += 1;
        *seq
    }

    fn current(&self, store: &str, path: &str, seq: u64) -> bool {
        self.seq.get(&(store.into(), path.into())) == Some(&seq)
    }

    fn activate(&mut self, store: &str, path: &str) {
        let Some(open) = self.stores.get_mut(store) else { return };
        if open.active.as_deref() == Some(path) {
            return;
        }
        open.active = Some(path.into());
        if let Some(ready) = self.ready(store, path) {
            ready.fresh_editor();
        }
    }
}

/// The key the Files view keeps its markdown drafts under, by the files key they
/// are open with, so one being edited there draws no chip in the Docs tab.
pub fn files_key(files: &str) -> String {
    format!("files\n{files}")
}

/// The key a bot's Library keeps the doc it has open under.
pub fn library_key(session: &str) -> String {
    format!("library\n{session}")
}

/// The docs open under `store`, in the order they were opened.
pub fn docs<'a>(app: &'a App, store: &str) -> &'a [Doc] {
    app.part::<Docs>()
        .and_then(|d| d.stores.get(store))
        .map_or(&[], |open| &open.docs)
}

/// The one the Docs tab shows.
pub fn active<'a>(app: &'a App, store: &str) -> Option<&'a Doc> {
    let path = app.part::<Docs>()?.stores.get(store)?.active.as_deref()?;
    find(app, store, path)
}

pub fn find<'a>(app: &'a App, store: &str, path: &str) -> Option<&'a Doc> {
    docs(app, store).iter().find(|d| d.path == path)
}

/// The store and path of the doc the caret is in.
pub fn typed_in(app: &App, tx: &Tx) -> Option<(String, String)> {
    let field = tx.focused()?;
    let stores = app.part::<Docs>()?.stores.iter();
    let mut all = stores.flat_map(|(store, open)| open.docs.iter().map(move |d| (store, &d.path)));
    let (store, path) = all.find(|(store, path)| field == field_key(store, path))?;
    Some((store.clone(), path.clone()))
}

/// The draft's own text field, for `El::on_edit_opt`.
pub fn edit<'a>(app: &'a mut App, store: &str, path: &str) -> Option<&'a mut TextEdit> {
    Some(&mut app.part_mut::<Docs>().ready(store, path)?.edit)
}

/// Puts a doc in place as it stands, over one with the same path. For scenes and tests.
pub fn put(app: &mut App, store: &str, doc: Doc) {
    let open = app.part_mut::<Docs>().stores.entry(store.into()).or_default();
    open.active.get_or_insert_with(|| doc.path.clone());
    match open.docs.iter_mut().find(|d| d.path == doc.path) {
        Some(held) => *held = doc,
        None => open.docs.push(doc),
    }
}

/// Opens a markdown file in the Docs tab and brings the tab forward. One already
/// open is only brought forward: reading it again could cost a draft.
pub fn open_doc(app: &mut App, session: &str, path: &str, tx: &mut Tx) {
    let state = app.part_mut::<Docs>();
    if state.find(session, path).is_some() {
        state.activate(session, path);
    } else {
        let open = state.stores.entry(session.into()).or_default();
        open.docs.push(Doc {
            path: path.into(),
            mode: Mode::View,
            body: Body::Loading,
        });
        open.active = Some(path.into());
        read(app, session, path, |body, reply| {
            *body = match reply {
                Ok(text) => Body::Ready(Ready::new(text)),
                Err(why) => Body::Failed(why),
            };
        });
    }
    app.act(Action::Panel(Some(PanelTab::Docs)), tx);
}

/// Sends a read, and gives `land` the doc's body and the answer if both still stand.
fn read(app: &mut App, store: &str, path: &str, land: Land) {
    let seq = app.part_mut::<Docs>().issue(store, path);
    let (store, path) = (store.to_string(), path.to_string());
    app.call("read_doc", json!({ "path": path }), move |app, reply, _| {
        land_read(app, &store, &path, seq, land, reply);
    });
}

/// Marks a request, so an older one's answer is dropped.
#[cfg(test)]
pub(crate) fn issue(app: &mut App, store: &str, path: &str) -> u64 {
    app.part_mut::<Docs>().issue(store, path)
}

type Land = fn(&mut Body, Result<String, String>);

pub(crate) fn land_read(app: &mut App, store: &str, path: &str, seq: u64, land: Land, reply: Reply) {
    let state = app.part_mut::<Docs>();
    if !state.current(store, path, seq) {
        return;
    }
    if let Some(doc) = state.find(store, path) {
        land(&mut doc.body, text_of(reply));
    }
}

fn text_of(reply: Reply) -> Result<String, String> {
    match reply {
        Ok(Value::String(text)) => Ok(text),
        Ok(other) => Err(error_text(&other)),
        Err(e) => Err(error_text(&e)),
    }
}

pub fn select_doc(app: &mut App, session: &str, path: &str) {
    app.part_mut::<Docs>().activate(session, path);
}

/// Closes a doc, draft and all. Closing the active one shows the next, else the previous.
pub fn close_doc(app: &mut App, store: &str, path: &str) {
    let state = app.part_mut::<Docs>();
    let Some(open) = state.stores.get_mut(store) else {
        return;
    };
    let Some(at) = open.docs.iter().position(|d| d.path == path) else {
        return;
    };
    open.docs.remove(at);
    let next = open.docs.get(at).or(at.checked_sub(1).and_then(|i| open.docs.get(i)));
    let next = next.map(|d| d.path.clone());
    if open.active.as_deref() == Some(path) {
        open.active = None;
        if let Some(next) = next {
            state.activate(store, &next);
        }
    }
    state.issue(store, path);
    state.synced.remove(&(store.to_string(), path.to_string()));
}

/// Closes a doc the reader said to discard. One saving stays: the write went out
/// while the question was up, and can't be called off.
pub fn discard_doc(app: &mut App, store: &str, path: &str) -> bool {
    let saving = find(app, store, path).is_some_and(Doc::saving);
    if !saving {
        close_doc(app, store, path);
    }
    !saving
}

pub fn set_mode(app: &mut App, store: &str, path: &str, mode: Mode) {
    let Some(doc) = app.part_mut::<Docs>().find(store, path) else {
        return;
    };
    if std::mem::replace(&mut doc.mode, mode) == mode {
        return;
    }
    if let Body::Ready(ready) = &mut doc.body {
        ready.fresh_editor();
    }
}

/// Reads the file and takes it, draft or no draft.
pub fn reload_doc(app: &mut App, store: &str, path: &str) {
    if find(app, store, path).is_none_or(|d| d.ready().is_none() || d.saving()) {
        return;
    }
    read(app, store, path, |body, reply| {
        let Body::Ready(ready) = body else { return };
        match reply {
            Ok(text) => {
                ready.adopt(&text);
                ready.save_error = None;
            }
            Err(why) => ready.save_error = Some(why),
        }
    });
}

/// A save sent and not yet answered.
pub(crate) struct Sent {
    store: String,
    path: String,
    seq: u64,
    pub(crate) text: String,
    /// What the file is expected to say still. `None` overwrites whatever it says.
    pub(crate) expect: Option<String>,
}

/// Writes the draft. The server compares the file with what the draft was made
/// from first, and answers `stale` with nothing written where it moved; `force`
/// is the reader having been shown that and wanting theirs anyway.
pub fn save_doc(app: &mut App, store: &str, path: &str, force: bool) {
    let Some(sent) = begin_save(app, store, path, force) else {
        return;
    };
    let args = json!({ "path": sent.path, "text": sent.text, "expect": sent.expect });
    app.call("save_doc", args, move |app, reply, _| land_save(app, sent, reply));
}

pub(crate) fn begin_save(app: &mut App, store: &str, path: &str, force: bool) -> Option<Sent> {
    let state = app.part_mut::<Docs>();
    let ready = state.ready(store, path)?;
    if ready.saving || (ready.stale && !force) {
        return None;
    }
    ready.saving = true;
    ready.save_error = None;
    let (text, expect) = (ready.draft().into_owned(), (!force).then(|| ready.base.clone()));
    Some(Sent {
        store: store.into(),
        path: path.into(),
        seq: state.issue(store, path),
        text,
        expect,
    })
}

pub(crate) fn land_save(app: &mut App, sent: Sent, reply: Reply) {
    let state = app.part_mut::<Docs>();
    if !state.current(&sent.store, &sent.path, sent.seq) {
        return;
    }
    let Some(ready) = state.ready(&sent.store, &sent.path) else {
        return;
    };
    ready.saving = false;
    match reply {
        Ok(outcome) if outcome == "stale" => ready.stale = true,
        // What was sent, not what the draft says now: typing goes on during a save.
        Ok(_) => {
            ready.base = sent.text;
            ready.stale = false;
        }
        Err(e) => ready.save_error = Some(error_text(&e)),
    }
}

/// What ⌘S does on a doc: nothing where there is nothing to write.
pub fn save_if_dirty(app: &mut App, store: &str, path: &str) {
    if find(app, store, path).is_some_and(Doc::dirty) {
        save_doc(app, store, path, false);
    }
}

/// Reads the doc the Docs tab shows again, for ⌘R, the Refresh button and the tab coming on screen.
pub fn refresh_active(app: &mut App, session: &str) {
    if let Some(path) = active(app, session).map(|d| d.path.clone()) {
        refresh_doc(app, session, &path);
    }
}

/// Reads one open doc again, by [`Ready::take_disk`]'s rules, so it is safe
/// while somebody types. A doc whose first read failed is tried again.
pub fn refresh_doc(app: &mut App, store: &str, path: &str) {
    if find(app, store, path).is_none_or(|d| matches!(d.body, Body::Loading) || d.saving()) {
        return;
    }
    read(app, store, path, |body, reply| match (body, reply) {
        (Body::Ready(ready), Ok(text)) => ready.take_disk(&text),
        (Body::Ready(ready), Err(why)) => ready.save_error = Some(why),
        (body, Ok(text)) => *body = Body::Ready(Ready::new(text)),
        (body, Err(why)) => *body = Body::Failed(why),
    });
}

/// Hands a doc the text the Files view or the Library read for it. They own the
/// reading and the watching there, and this only the draft. Text handed over
/// before is no news: it can be a read from before a save, landing after it.
pub fn sync_doc(app: &mut App, store: &str, path: &str, text: &str) {
    let state = app.part_mut::<Docs>();
    let before = state.synced.insert((store.into(), path.into()), text.into());
    if before.as_deref() == Some(text) && state.find(store, path).is_some() {
        return;
    }
    match state.find(store, path) {
        None => state.stores.entry(store.into()).or_default().docs.push(Doc {
            path: path.into(),
            mode: Mode::View,
            body: Body::Ready(Ready::new(text)),
        }),
        // Mid-save the read is the save's own echo, or a write its check answers for.
        Some(Doc {
            body: Body::Ready(ready),
            ..
        }) if !ready.saving => ready.take_disk(text),
        Some(_) => {}
    }
}

/// Drops what a deleted session held, its Files and Library drafts included.
pub fn forget(app: &mut App, session: &str) {
    let state = app.part_mut::<Docs>();
    for store in [session.to_string(), files_key(session), library_key(session)] {
        state.stores.remove(&store);
        state.synced.retain(|(of, _), _| *of != store);
        for ((of, _), seq) in &mut state.seq {
            if *of == store {
                *seq += 1;
            }
        }
    }
    state.closing.take_if(|(of, _)| of == session);
}

/// Every Files tab close asks here first, and `true` holds it. A draft with
/// edits raises [`file_close_question`]; a clean one goes with its tab. While a
/// save is out it holds without asking, since the write can't be called off.
pub fn hold_file_close(app: &mut App, files: &str, path: &str) -> bool {
    let store = files_key(files);
    let Some(doc) = find(app, &store, path) else {
        return false;
    };
    if !doc.dirty() {
        close_doc(app, &store, path);
        return false;
    }
    if !doc.saving() {
        app.part_mut::<Docs>().closing = Some((files.into(), path.into()));
    }
    true
}

/// The Files tab waiting on "Close without saving?": its files key and path.
pub fn file_close_question(app: &App) -> Option<(&str, &str)> {
    let (files, path) = app.part::<Docs>()?.closing.as_ref()?;
    Some((files, path))
}

/// Settles that question. What it answers is the tab to close, its draft gone:
/// see [`discard_doc`].
pub fn answer_file_close(app: &mut App, discard: bool) -> Option<(String, String)> {
    let (files, path) = app.part_mut::<Docs>().closing.take().filter(|_| discard)?;
    discard_doc(app, &files_key(&files), &path).then_some((files, path))
}

/// Whose docs are on screen or behind it.
pub fn session(app: &App) -> Option<&str> {
    let none = matches!(app.nav.page, Page::NewTask | Page::NewBot);
    app.nav.session.as_deref().filter(|_| !none)
}

/// Has the server watch the open docs of the session on screen, and only those.
pub fn watch(app: &mut App) {
    let want = session(app).map_or(Vec::new(), |id| docs(app, id).iter().map(|d| d.path.clone()).collect());
    app.part_mut::<Docs>().watch.want = want;
    send_watch(app);
}

/// The server forgets what a client watched when it goes.
pub fn rewatch(app: &mut App) {
    app.part_mut::<Docs>().watch.armed.clear();
    send_watch(app);
}

fn send_watch(app: &mut App) {
    let watch = &mut app.part_mut::<Docs>().watch;
    if watch.out || watch.want == watch.armed {
        return;
    }
    watch.out = true;
    watch.armed = watch.want.clone();
    // Scoped, since the Files view holds a set of its own.
    let args = json!({ "scope": "docs", "paths": watch.want });
    // Best effort: a failed one leaves the Refresh button.
    app.call("watch_docs", args, |app, _, _| {
        app.part_mut::<Docs>().watch.out = false;
        send_watch(app);
    });
}
