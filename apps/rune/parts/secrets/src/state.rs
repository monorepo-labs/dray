//! What the open cards hold: what was typed and picked, and what is on its way.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{El, SecretInput, TextEdit, Tx, el};
use ui_base::{App, Cover, Page, View};
use ui_vault::passphrase_problem;

use crate::ask::{Ask, is_open};
use crate::bits;
use crate::choices::VaultPlace;

/// Every open card, by its request id; a group's by its first.
#[derive(Default)]
pub struct State {
    pub singles: HashMap<String, Single>,
    pub groups: HashMap<String, Group>,
    pub sign_ins: HashMap<String, SignInCard>,
    /// The vault menu's search. One menu is open at a time.
    pub query: TextEdit,
    pub in_search: bool,
    /// The cards on screen, by their frames' keys.
    mounted: HashSet<String>,
    /// The chat last open, none being a new task.
    open: Option<String>,
    /// How often the reader has left a chat. A paste field takes the caret
    /// again on each return, but not on a scroll back.
    pub visit: u32,
}

/// The key of a card's frame. A group's differs from its first ask's own, so
/// one that turns into the other starts over.
pub fn frame_key(id: &str, group: bool) -> String {
    format!("secret/{id}{}", if group { "/group" } else { "" })
}

impl State {
    pub fn single(&mut self, id: &str) -> &mut Single {
        self.singles.entry(id.into()).or_default()
    }

    pub fn group(&mut self, id: &str) -> &mut Group {
        self.groups.entry(id.into()).or_default()
    }

    pub fn sign_in(&mut self, id: &str) -> &mut SignInCard {
        self.sign_ins.entry(id.into()).or_default()
    }

    /// Whether the card for `id` is on screen.
    pub fn is_up(&self, id: &str, group: bool) -> bool {
        self.mounted.contains(&frame_key(id, group))
    }

    /// Drops what a card held, its typed value with it.
    pub fn forget(&mut self, id: &str) {
        self.singles.remove(id);
        self.groups.remove(id);
        self.sign_ins.remove(id);
        for group in self.groups.values_mut() {
            group.fields.remove(id);
        }
    }

    /// The ask was answered. A card on screen stays up a moment longer, caret and
    /// all, and drops what it held as it leaves.
    pub fn answered(&mut self, id: &str) {
        if !self.is_up(id, false) && !self.is_up(id, true) {
            return self.forget(id);
        }
        for group in self.groups.values_mut().filter(|g| g.fields.len() > 1) {
            group.fields.remove(id);
        }
    }

    /// Rune hands the caret to a field that comes back still marked as
    /// holding it, wherever the reader has put it meanwhile.
    fn blur(&mut self, id: &str) {
        if let Some(c) = self.singles.get_mut(id) {
            c.value.focused = false;
            c.unlock.set_focused(false);
            c.new_pass.blur();
        }
        if let Some(c) = self.sign_ins.get_mut(id) {
            c.code.focused = false;
        }
        if let Some(g) = self.groups.get_mut(id) {
            g.unlock.set_focused(false);
            g.new_pass.blur();
            g.fields.values_mut().for_each(|f| f.value.focused = false);
        }
    }

    /// The reader went on from a chat: whatever was typed in its cards goes,
    /// those scrolled out of sight with the rest.
    fn forget_unseen(&mut self) {
        let up = &self.mounted;
        self.singles.retain(|id, _| up.contains(&frame_key(id, false)));
        self.sign_ins.retain(|id, _| up.contains(&frame_key(id, false)));
        self.groups.retain(|id, _| up.contains(&frame_key(id, true)));
    }
}

/// Past the moment the transcript holds an answered card.
const GONE: Duration = Duration::from_secs(1);

/// The ask was answered. What its card held goes with the card, and on a clock
/// where no frame is drawn to say it left.
pub fn answered(app: &mut App, id: &str) {
    app.part_mut::<State>().answered(id);
    let id = id.to_string();
    bits::after(app, GONE, move |app, _| app.part_mut::<State>().forget(&id));
}

/// A field that masks what is typed and wipes it when it goes.
pub fn masked() -> TextEdit {
    TextEdit::new("").secure()
}

/// A saved secret a card could send: on the card's own machine where `server`
/// is `None`, else on the one named, which can't seal while `locked`.
#[derive(Clone, Debug)]
pub struct VaultRow {
    pub name: String,
    pub server: Option<String>,
    pub locked: bool,
}

impl VaultRow {
    pub fn here(name: impl Into<String>) -> VaultRow {
        VaultRow {
            name: name.into(),
            server: None,
            locked: false,
        }
    }
}

/// Whether it is still locked says nothing about which one it is.
impl PartialEq for VaultRow {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.server == other.server
    }
}

/// What the card would send.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Paste,
    Row(VaultRow),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Paste,
    Saved,
    Elsewhere,
    Decline,
}

/// Which of its controls a single card shows. The caret follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Paste,
    Saved,
    Elsewhere,
    Locked,
    Reset,
}

#[derive(Default)]
pub struct NewPass {
    pub passphrase: SecretInput,
    pub repeat: SecretInput,
}

impl NewPass {
    /// Whether it can be set: long enough, and typed the same twice.
    pub fn ready(&self) -> bool {
        let problem = |p: &str| self.repeat.expose_secret(|r| passphrase_problem(p, r));
        self.passphrase.expose_secret(problem).is_none()
    }

    pub fn differs(&self) -> bool {
        !self.repeat.is_empty() && !self.passphrase.ct_eq(&self.repeat)
    }

    fn blur(&mut self) {
        self.passphrase.set_focused(false);
        self.repeat.set_focused(false);
    }
}

/// A card for one name.
pub struct Single {
    pub value: TextEdit,
    pub keep: bool,
    pub auto: bool,
    pub sending: Option<Answer>,
    pub reset_sending: bool,
    pub error: Option<String>,
    pub chosen: Option<Choice>,
    /// Where Paste a new one's back arrow returns to.
    pub back: Option<VaultRow>,
    /// A vault reset here leaves nothing of this machine's to pick.
    pub was_reset: bool,
    pub new_pass: NewPass,
    pub unlock: SecretInput,
    pub wrong: bool,
    pub resetting: bool,
    pub place: VaultPlace,
    /// The controls the caret was last put in, and on which visit.
    pub shown: Option<(Mode, u32)>,
}

impl Default for Single {
    fn default() -> Self {
        Single {
            value: masked(),
            keep: true,
            auto: false,
            sending: None,
            reset_sending: false,
            error: None,
            chosen: None,
            back: None,
            was_reset: false,
            new_pass: NewPass::default(),
            unlock: SecretInput::default(),
            wrong: false,
            resetting: false,
            place: VaultPlace::Card,
            shown: None,
        }
    }
}

impl Single {
    pub fn busy(&self) -> bool {
        self.sending.is_some() || self.reset_sending
    }
}

/// One name's row in a card for several.
pub struct Field {
    pub value: TextEdit,
    pub filled: bool,
    pub pasting: bool,
    pub pick: String,
    pub keep: bool,
    pub auto: bool,
    pub declined: bool,
    /// Paste a new one chosen over Use from another machine.
    pub chose_paste: bool,
    /// The machine Use from reads, where several hold it.
    pub source: Option<String>,
}

impl Field {
    pub fn fresh(ask: &Ask) -> Field {
        let pick = ask.closest.as_ref().or(ask.saved_names.first()).unwrap_or(&ask.name);
        Field {
            value: masked(),
            filled: false,
            pasting: ask.closest.is_none(),
            pick: pick.clone(),
            keep: false,
            auto: false,
            declined: false,
            chose_paste: false,
            source: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    Share,
    Decline,
}

/// A card for several names asked together.
pub struct Group {
    pub fields: HashMap<String, Field>,
    pub sending: Option<Sharing>,
    pub error: Option<String>,
    pub new_pass: NewPass,
    pub unlock: SecretInput,
    pub wrong: bool,
    pub place: VaultPlace,
    /// The caret was put in it once, on arrival.
    pub focused: bool,
    /// The row whose saved secret is being picked, and the search over them.
    pub picking: Option<String>,
    pub query: TextEdit,
}

impl Default for Group {
    fn default() -> Self {
        Group {
            fields: HashMap::new(),
            sending: None,
            error: None,
            new_pass: NewPass::default(),
            unlock: SecretInput::default(),
            wrong: false,
            place: VaultPlace::Card,
            focused: false,
            picking: None,
            query: TextEdit::default(),
        }
    }
}

impl Group {
    pub fn field(&mut self, ask: &Ask) -> &mut Field {
        self.fields.entry(ask.id.clone()).or_insert_with(|| Field::fresh(ask))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignAnswer {
    Done,
    Send,
    Decline,
}

/// A card asking the reader to sign in somewhere.
#[derive(Default)]
pub struct SignInCard {
    pub code: TextEdit,
    pub sending: Option<SignAnswer>,
    pub error: Option<String>,
    /// The code was just copied; which copy, so an older one's timer clears nothing.
    pub copied: Option<u32>,
    pub copies: u32,
    /// The copy Open made and still says it did.
    pub said: Option<u32>,
    /// Open was pressed and the link has yet to open.
    pub opening: bool,
    /// The visit the caret was last put in the code field on.
    pub focused: Option<u32>,
}

/// Whether the caret may go to a card in `session`: never one drawn beside
/// another session's chat.
pub fn takes_caret(app: &App, session: &str) -> bool {
    app.nav.session.as_deref() == Some(session)
}

/// A card came up, its frame under the key `frame`.
pub fn mounted(app: &mut App, frame: &str) {
    app.part_mut::<State>().mounted.insert(frame.into());
}

/// A card left the screen. The transcript drops the rows it scrolls away, so
/// one still open in the chat being read keeps what was typed into it.
pub fn unmounted(app: &mut App, session: &str, id: &str, frame: &str) {
    let st = app.part_mut::<State>();
    st.mounted.remove(frame);
    st.blur(id);
    if !(takes_caret(app, session) && is_open(app, session, id)) {
        app.part_mut::<State>().forget(id);
    }
}

/// Drawn to hear the reader go on to another chat or a new task, and in it,
/// while a chat is what they look at, to hear that come and go. A card scrolled
/// away hears neither for itself. A page over the app takes this away too, so
/// only coming up for another chat says the last one was left.
pub fn watch(app: &App) -> El {
    let session = app.nav.session.clone();
    let up = app.nav.page == Page::Task && app.nav.view == View::Chat;
    let unseen = |key: String| el().key(key).absolute(0.0, 0.0).size(0.0, 0.0);
    let read = session.clone().filter(|_| up).map(|session| {
        unseen("read".into())
            .on_mount(move |app: &mut App, tx: &mut Tx| crate::read_again(app, &session, tx))
            .on_unmount(|app: &mut App, _: &mut Tx| app.part_mut::<State>().visit += 1)
    });
    unseen(format!("secrets/{}", session.as_deref().unwrap_or_default()))
        .on_mount(move |app: &mut App, _: &mut Tx| {
            let st = app.part_mut::<State>();
            if st.open != session {
                st.open = session.clone();
                st.forget_unseen();
            }
        })
        .on_unmount(|app: &mut App, _: &mut Tx| {
            // The sign-in page in the app's place: React unmounts the app.
            if app.cover() == Some(Cover::Instead) {
                let st = app.part_mut::<State>();
                st.mounted.clear();
                st.forget_unseen();
            }
        })
        .children(read)
}
