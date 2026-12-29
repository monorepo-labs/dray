//! Every chord the app binds, in one place (`lib/shortcuts.ts`), and the
//! reader's own over them (`hooks/useShortcuts.ts`).
//!
//! A part asks [`pressed`] rather than reading keys itself, so a rebinding made
//! in Settings reaches it. Settings' recorder is the one other reader.

use std::borrow::Cow;
use std::collections::BTreeMap;

use rune::{KeyEvent, PhysicalInput, Tx, dom_code, dom_key};
use serde_json::{Value, json};

use crate::App;
use crate::platform::MAC;

/// One combination, stored as the React app stores it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The key as a browser names it: `n`, `ArrowUp`, `{`.
    pub key: Cow<'static, str>,
    /// ⌘ on a Mac, Ctrl elsewhere.
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
    /// The physical key taken beside `key`, only where a modifier moves the character.
    pub code: Option<Cow<'static, str>>,
}

const fn k(key: &'static str) -> Chord {
    Chord {
        key: Cow::Borrowed(key),
        meta: true,
        shift: false,
        alt: false,
        code: None,
    }
}

impl Chord {
    const fn shift(mut self) -> Chord {
        self.shift = true;
        self
    }

    const fn alt(mut self) -> Chord {
        self.alt = true;
        self
    }

    const fn bare(mut self) -> Chord {
        self.meta = false;
        self
    }

    fn code(mut self, code: &'static str) -> Chord {
        self.code = Some(Cow::Borrowed(code));
        self
    }

    /// Two the matcher would treat as one. `code` is a second spelling of `key`,
    /// so it is not compared.
    pub fn same(&self, other: &Chord) -> bool {
        self.key.to_lowercase() == other.key.to_lowercase()
            && (self.meta, self.shift, self.alt) == (other.meta, other.shift, other.alt)
    }

    /// The chord a keystroke asks for, or `None` for one that cannot be a chord:
    /// a bare character, a modifier alone, Escape.
    pub fn from_press(e: &Press) -> Option<Chord> {
        if ["Meta", "Control", "Alt", "Shift", "Escape"].contains(&e.key.as_str()) {
            return None;
        }
        let (meta, one) = (e.meta || e.ctrl, single(&e.key));
        let physical = e
            .code
            .and_then(|c| c.strip_prefix("Key").or_else(|| c.strip_prefix("Digit")))
            .filter(|c| single(c));
        let (key, code) = match physical {
            Some(letter) if e.alt => (letter.to_lowercase(), e.code),
            _ if e.shift && one && !e.key.chars().all(|c| c.is_ascii_alphanumeric()) => (e.key.clone(), e.code),
            _ => (e.key.clone(), None),
        };
        let one = single(&key);
        if !meta && !e.alt && (one || !e.shift) {
            return None;
        }
        Some(Chord {
            key: if one { key.to_lowercase() } else { key }.into(),
            meta,
            shift: e.shift,
            alt: e.alt,
            code: code.map(Cow::Borrowed),
        })
    }

    /// `useHotkey`'s own match. With Option the letter is read off the physical
    /// key, since a Mac types another character under it.
    fn matches(&self, e: &Press, platform_only: bool) -> bool {
        let key = e.key.to_lowercase() == self.key.to_lowercase()
            || (self.alt
                && single(&self.key)
                && e.code.and_then(|c| c.strip_prefix("Key")) == Some(self.key.to_uppercase().as_str()))
            || (self.code.is_some() && self.code.as_deref() == e.code);
        // Either accelerator, whichever machine this is, unless the other is
        // already the system's: ⌃D deletes forward in every Mac text field.
        let meta = match (self.meta, platform_only) {
            (true, true) => {
                if MAC {
                    e.meta
                } else {
                    e.ctrl
                }
            }
            (true, false) => e.meta || e.ctrl,
            (false, _) => !e.meta && !e.ctrl,
        };
        key && meta && e.shift == self.shift && e.alt == self.alt
    }

    /// Chords the system means something by, which the recorder refuses. ⌘W is
    /// not one: this app has one window, and quitting asks.
    pub fn reserved(&self) -> bool {
        let quits = !Shortcut::Quit.offered() && self.same(&k("q"));
        quits || self.same(&k("z").shift()) || ["a", "x", "c", "v", "z"].iter().any(|key| self.same(&k(key)))
    }

    /// The key's own cap, with the modifiers left off.
    pub fn key_label(&self) -> String {
        match self.code.as_deref() {
            Some("BracketLeft") => return "[".into(),
            Some("BracketRight") => return "]".into(),
            _ => {}
        }
        match &*self.key {
            "ArrowUp" => "↑".into(),
            "ArrowDown" => "↓".into(),
            "ArrowLeft" => "←".into(),
            "ArrowRight" => "→".into(),
            "Enter" => "⏎".into(),
            "Escape" => "Esc".into(),
            " " => "Space".into(),
            "Backspace" => "⌫".into(),
            "Delete" => "⌦".into(),
            key if single(key) => key.to_uppercase(),
            key => key.into(),
        }
    }

    /// The modifiers' caps, in the order the app draws them. Shift is spelled
    /// out: beside an arrow, ⇧ reads as a third arrow.
    pub fn modifier_labels(&self) -> Vec<&'static str> {
        let caps = [
            (self.meta, if MAC { "⌘" } else { "Ctrl" }),
            (self.alt, if MAC { "⌥" } else { "Alt" }),
            (self.shift, "Shift"),
        ];
        caps.into_iter().filter(|(on, _)| *on).map(|(_, cap)| cap).collect()
    }

    /// Its caps, one string each.
    pub fn caps(&self) -> Vec<String> {
        let mods = self.modifier_labels().into_iter().map(str::to_string);
        mods.chain([self.key_label()]).collect()
    }

    fn read(v: &Value) -> Option<Chord> {
        let key = v["key"].as_str().filter(|key| !key.is_empty())?;
        let on = |name: &str| v[name].as_bool().unwrap_or(false);
        Some(Chord {
            key: key.to_string().into(),
            meta: on("meta"),
            shift: on("shift"),
            alt: on("alt"),
            code: v["code"].as_str().map(|c| c.to_string().into()),
        })
    }

    fn write(&self) -> Value {
        let mut v = json!({ "key": self.key, "meta": self.meta, "shift": self.shift, "alt": self.alt });
        if let Some(code) = &self.code {
            v["code"] = json!(code);
        }
        v
    }
}

fn single(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some() && chars.next().is_none()
}

/// A keystroke as a browser reports it, which is what the rules here are written over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    pub key: String,
    /// The physical key, `KeyO`. `None` for a key with none behind it.
    pub code: Option<&'static str>,
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Press {
    /// The key a handler is seeing.
    pub fn of(ev: &KeyEvent, tx: &Tx) -> Press {
        let held = crate::digits::Mods::of(ev.mods);
        Press {
            key: dom_key(&ev.key).unwrap_or_default().into_owned(),
            code: tx.physical_key().and_then(dom_code),
            meta: held.meta,
            ctrl: held.ctrl,
            alt: held.alt,
            shift: held.shift,
        }
    }

    /// ⌥N, ⌥E and the other accents a Mac starts with ⌥. Rune sends no key for
    /// one until the letter under the accent is typed, so whoever records a chord
    /// reads these from its own `on_physical_input`. `None` for any other key.
    pub fn accent(input: &PhysicalInput) -> Option<Press> {
        if MAC { started_accent(input) } else { None }
    }
}

fn started_accent(input: &PhysicalInput) -> Option<Press> {
    let PhysicalInput::Key {
        key,
        mods,
        pressed: true,
        text: None,
        ..
    } = input
    else {
        return None;
    };
    let code = dom_code(*key)?;
    let letter = code.strip_prefix("Key").or((code == "Backquote").then_some("`"))?;
    (mods.alt && !(mods.cmd || mods.ctrl || mods.logo)).then(|| Press {
        key: letter.to_lowercase(),
        code: Some(code),
        alt: true,
        shift: mods.shift,
        ..Press::default()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutGroup {
    General,
    Sessions,
    Panels,
    Composer,
    Notifications,
}

impl ShortcutGroup {
    /// In the order Settings lists them.
    pub const ALL: [ShortcutGroup; 5] = [
        Self::General,
        Self::Sessions,
        Self::Panels,
        Self::Composer,
        Self::Notifications,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Sessions => "Sessions",
            Self::Panels => "Panels and views",
            Self::Composer => "Composer",
            Self::Notifications => "Notifications",
        }
    }
}

macro_rules! shortcuts {
    ($($group:ident { $($name:ident $id:literal $label:literal $chord:expr;)* })*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Shortcut { $($($name),*),* }

        impl Shortcut {
            /// Every one, in the order Settings lists them within a group.
            pub const ALL: &[Shortcut] = &[$($(Shortcut::$name),*),*];

            /// What a rebinding is stored under. Changing one orphans the reader's own.
            pub const fn id(self) -> &'static str {
                match self { $($(Shortcut::$name => $id),*),* }
            }

            /// What the reader calls it.
            pub const fn label(self) -> &'static str {
                match self { $($(Shortcut::$name => $label),*),* }
            }

            pub const fn group(self) -> ShortcutGroup {
                match self { $($(Shortcut::$name => ShortcutGroup::$group),*),* }
            }

            /// The chord this build ships.
            pub fn default_chord(self) -> Chord {
                match self { $($(Shortcut::$name => $chord),*),* }
            }
        }
    };
}

shortcuts! {
    Sessions {
        SessionNew "session.new" "New task" k("n");
        SessionPrev "session.prev" "Previous session" k("ArrowUp").shift();
        SessionNext "session.next" "Next session" k("ArrowDown").shift();
        GroupPrev "group.prev" "Previous project" k("ArrowUp").alt();
        GroupNext "group.next" "Next project" k("ArrowDown").alt();
        FilterPrev "filter.prev" "Previous project filter" k("ArrowLeft").alt();
        FilterNext "filter.next" "Next project filter" k("ArrowRight").alt();
        Search "search" "Search sessions" k("f");
        TabClose "tab.close" "Close tab or pane" k("w");
    }
    Panels {
        SidebarToggle "sidebar.toggle" "Toggle sidebar" k("b");
        PanelToggle "panel.toggle" "Toggle right panel" k("e");
        PanelSide "panel.side" "Move panel to the other side" k("e").alt();
        PanelTabPrev "panel.tab.prev" "Previous panel tab" k("[").alt().code("BracketLeft");
        PanelTabNext "panel.tab.next" "Next panel tab" k("]").alt().code("BracketRight");
        PanelRefresh "panel.refresh" "Refresh panel or reload page" k("r");
        BrowserNewTab "browser.newTab" "New browser tab" k("t");
        DocSave "doc.save" "Save doc" k("s");
        SubtabPrev "subtab.prev" "Previous tab in the view or panel" k("ArrowLeft").shift();
        SubtabNext "subtab.next" "Next tab in the view or panel" k("ArrowRight").shift();
        TabPrev "tab.prev" "Previous tab" k("{").shift().code("BracketLeft");
        TabNext "tab.next" "Next tab" k("}").shift().code("BracketRight");
        TabReopen "tab.reopen" "Reopen closed tab" k("t").shift();
        ChatBottom "chat.bottom" "Scroll chat to bottom" k("ArrowDown");
        FeedOpen "feed.open" "Open the Feed" k("j");
        IssuesOpen "issues.open" "Open issues" k("i");
        PullsOpen "pulls.open" "Open pull requests" k("p");
        IssuesSearch "issues.search" "Search issues or pull requests" k("f").shift();
    }
    Composer {
        Dictate "dictate" "Dictate" k("d");
        Attach "attach" "Attach files" k("o").alt();
        ModelNext "model.next" "Next model" k("Tab").bare().shift();
        MentionKind "mention.kind" "Switch issues and pull requests in the # menu" k("Tab").bare().shift();
        EffortNext "effort.next" "Next effort level" k("e").shift();
        ComposerFast "composer.fast" "Toggle fast mode" k("f").shift();
        HarnessNext "harness.next" "Next agent" k("a").shift();
        WorktreeToggle "worktree.toggle" "Toggle worktree" k("t").shift();
        ProjectNext "project.next" "Next project in picker" k("p").shift();
        ServerNext "server.next" "Next server in picker" k("s").shift();
        QueueSend "queue.send" "Send queued prompts now" k("Enter");
        ComposerDraft "composer.draft" "Save as draft" k("s");
        AgentUpdate "agent.update" "Update the agent's CLI" k("u");
    }
    Notifications {
        NoticeTake "notice.take" "Open the notification" k("g");
        NoticeDelete "notice.delete" "Delete worktree from notification" k("d").shift();
    }
    General {
        Settings "settings" "Settings" k(",");
        ThemeNext "theme.next" "Next theme" k("t").alt();
        ModeToggle "mode.toggle" "Toggle light and dark" k("l").alt();
        ZoomIn "zoom.in" "Zoom in" k("=");
        ZoomOut "zoom.out" "Zoom out" k("-");
        ZoomReset "zoom.reset" "Actual size" k("0");
        Quit "quit" "Quit Dray" k("q");
    }
}

/// The pairs that ship one chord: never bound at once, or one takes the key first.
///
/// Pairs rather than a flag on one row, so adding one names both sides.
pub const SHARED_CHORDS: [(Shortcut, Shortcut); 4] = [
    (Shortcut::IssuesSearch, Shortcut::ComposerFast),
    (Shortcut::DocSave, Shortcut::ComposerDraft),
    (Shortcut::TabReopen, Shortcut::WorktreeToggle),
    // Both on screen, but the `#` menu takes the key before the chord is read.
    (Shortcut::MentionKind, Shortcut::ModelNext),
];

/// Defaults a later build moved, and what they were: `None` for a row an older
/// build did not have. Such a row gives way to a chord the reader already bound.
fn previous_default(s: Shortcut) -> Option<Option<Chord>> {
    use Shortcut as S;
    Some(match s {
        S::PanelTabPrev => Some(k("{").shift().code("BracketLeft")),
        S::PanelTabNext => Some(k("}").shift().code("BracketRight")),
        S::PullsOpen => Some(k("i").shift()),
        S::FeedOpen
        | S::TabPrev
        | S::TabNext
        | S::TabReopen
        | S::ModeToggle
        | S::AgentUpdate
        | S::ServerNext
        | S::MentionKind => None,
        _ => return None,
    })
}

impl Shortcut {
    /// Whether these two are the exception in [`SHARED_CHORDS`].
    pub fn may_share(self, other: Shortcut) -> bool {
        SHARED_CHORDS.contains(&(self, other)) || SHARED_CHORDS.contains(&(other, self))
    }

    /// Whether this system has it at all. One it has not is no row in Settings
    /// and holds no chord. Quit is Linux's: a Mac has it on the menu bar, and
    /// Windows quits by Alt+F4.
    pub const fn offered(self) -> bool {
        cfg!(target_os = "linux") || !matches!(self, Self::Quit)
    }

    /// Only this system's own accelerator: the other spelling is a text field's.
    const fn platform_only(self) -> bool {
        matches!(
            self,
            Self::Dictate | Self::FeedOpen | Self::PullsOpen | Self::AgentUpdate | Self::Quit
        )
    }

    /// Given up while a text field has focus, which selects to the line's end with it.
    const fn skips_text(self) -> bool {
        matches!(self, Self::SubtabPrev | Self::SubtabNext)
    }

    /// Still answers under a page that covers the shell: it acts on the app as a whole.
    const fn app_wide(self) -> bool {
        matches!(
            self,
            Self::Settings
                | Self::ThemeNext
                | Self::ModeToggle
                | Self::PanelSide
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
        )
    }
}

const STORED: &str = "ade.shortcuts";

/// What the reader rebound. `None` is a row they unbound, which is not the same
/// as an absent one: that means whatever this build ships.
type Overrides = BTreeMap<Shortcut, Option<Chord>>;

/// The reader's chords over the defaults, held as read so a keystroke parses nothing.
#[derive(Default)]
pub(crate) struct Bound {
    held: Overrides,
    /// The Feed is on, so its chord is taken.
    feed: bool,
}

impl Bound {
    /// Off the preferences, with any row a new default pushed off its chord put right.
    pub(crate) fn load(prefs: &mut crate::Prefs) -> Bound {
        let read = coerce(prefs.get(STORED));
        let feed = crate::feed::on(prefs);
        let settled = yield_moved_defaults(&read, feed);
        if settled != read {
            prefs.set(STORED, write(&settled));
        }
        Bound { held: settled, feed }
    }

    fn chord(&self, s: Shortcut) -> Option<Chord> {
        resolve(&self.held, s, self.feed)
    }
}

/// Whether there is such a row at all: the Feed's is only there while it is on.
fn offers(s: Shortcut, feed: bool) -> bool {
    s.offered() && (feed || s != Shortcut::FeedOpen)
}

fn resolve(held: &Overrides, s: Shortcut, feed: bool) -> Option<Chord> {
    let chord = held.get(&s).cloned().unwrap_or_else(|| Some(s.default_chord()));
    chord.filter(|_| offers(s, feed))
}

/// A row that will not read is dropped, never the rest with it.
fn coerce(raw: Option<&Value>) -> Overrides {
    let Some(raw) = raw.and_then(Value::as_object) else {
        return Overrides::new();
    };
    let row = |s: &Shortcut| {
        let chord = match raw.get(s.id())? {
            Value::Null => None,
            v => Some(Chord::read(v)?),
        };
        Some((*s, chord))
    };
    Shortcut::ALL.iter().filter_map(row).collect()
}

fn write(held: &Overrides) -> Value {
    let row = |(s, chord): (&Shortcut, &Option<Chord>)| {
        let chord = chord.as_ref().map_or(Value::Null, Chord::write);
        (s.id().to_string(), chord)
    };
    Value::Object(held.iter().map(row).collect())
}

/// Puts a row whose default moved back where it was, wherever the reader holds
/// the new chord already, and unbinds it where the old one is taken too.
fn yield_moved_defaults(held: &Overrides, feed: bool) -> Overrides {
    let mut out = held.clone();
    for &s in Shortcut::ALL.iter().filter(|s| offers(**s, feed)) {
        let Some(previous) = previous_default(s).filter(|_| !held.contains_key(&s)) else {
            continue;
        };
        // Against every row as it now resolves, so the chord handed back cannot
        // land on one that was never rebound.
        let clashes = |chord: &Chord| {
            let mut others = Shortcut::ALL.iter().filter(|o| **o != s && !s.may_share(**o));
            others.any(|o| resolve(&out, *o, feed).is_some_and(|c| c.same(chord)))
        };
        if clashes(&s.default_chord()) {
            let back = previous.filter(|p| !clashes(p));
            out.insert(s, back);
        }
    }
    out
}

impl App {
    fn commit(&mut self, next: Overrides) {
        self.prefs.set(STORED, write(&next));
        self.bound.held = next;
    }

    /// Reads the chords again, as the Feed's comes or goes.
    pub(crate) fn rebind(&mut self) {
        self.bound = Bound::load(&mut self.prefs);
    }

    /// Whether Settings lists this shortcut here.
    pub fn offers(&self, s: Shortcut) -> bool {
        offers(s, self.bound.feed)
    }

    /// Which other shortcut holds `chord`, if any.
    pub fn holder_of(&self, chord: &Chord, except: Option<Shortcut>) -> Option<Shortcut> {
        let holds = |s: &Shortcut| {
            except.is_none_or(|e| e != *s && !e.may_share(*s)) && self.bound.chord(*s).is_some_and(|c| c.same(chord))
        };
        Shortcut::ALL.iter().copied().find(holds)
    }

    /// Rebinds a shortcut, or forgets the rebinding where `chord` is the default again.
    pub fn set_chord(&mut self, s: Shortcut, chord: Chord) {
        let mut next = self.bound.held.clone();
        if chord.same(&s.default_chord()) {
            next.remove(&s);
        } else {
            next.insert(s, Some(chord));
        }
        self.commit(next);
    }

    /// Puts the default back, unless another shortcut has since been moved onto
    /// it: then nothing changes and that one is answered, for the row to name.
    pub fn reset_chord(&mut self, s: Shortcut) -> Option<Shortcut> {
        let by = self.holder_of(&s.default_chord(), Some(s));
        if by.is_none() {
            let mut next = self.bound.held.clone();
            next.remove(&s);
            self.commit(next);
        }
        by
    }

    /// Leaves the action with no chord at all.
    pub fn clear_chord(&mut self, s: Shortcut) {
        let mut next = self.bound.held.clone();
        next.insert(s, None);
        self.commit(next);
    }

    /// Puts every default back.
    pub fn reset_chords(&mut self) {
        self.commit(Overrides::new());
    }

    /// Whether the reader has changed `s`, for Settings' reset button.
    pub fn rebound(&self, s: Shortcut) -> bool {
        self.bound.held.contains_key(&s)
    }

    /// Whether any shortcut is this key, whoever would take it.
    pub(crate) fn is_chord(&self, e: &Press) -> bool {
        let is = |s: &Shortcut| self.bound.chord(*s).is_some_and(|c| c.matches(e, s.platform_only()));
        Shortcut::ALL.iter().any(is)
    }
}

/// Its chord now, or `None` where the reader unbound it.
pub fn chord(app: &App, shortcut: Shortcut) -> Option<Chord> {
    app.bound.chord(shortcut)
}

/// Whether `key` is that shortcut. False while Settings or a full-window page
/// leaves it nothing to act on, so a part needs no check of its own.
pub fn pressed(app: &App, shortcut: Shortcut, key: &KeyEvent, tx: &Tx) -> bool {
    let free = !app.covered() || shortcut.app_wide();
    free && !(shortcut.skips_text() && tx.text_focused())
        && chord(app, shortcut).is_some_and(|c| c.matches(&Press::of(key, tx), shortcut.platform_only()))
}

/// What the reader calls it.
pub fn label(shortcut: Shortcut) -> &'static str {
    shortcut.label()
}

/// Whether `key` quits, under any page. Not in a terminal, whose shell has its
/// own use for Ctrl and a letter.
pub(crate) fn quits(app: &App, key: &KeyEvent, tx: &Tx) -> bool {
    let shell = || tx.focused().is_some_and(|f| f.starts_with("terminal/"));
    let kept = |c: &Chord| !c.shift && !c.alt && single(&c.key) && shell();
    chord(app, Shortcut::Quit).is_some_and(|c| c.matches(&Press::of(key, tx), true) && !kept(&c))
}

/// The caps a tooltip or a menu draws for it, in the app's own order.
pub fn keycaps(app: &App, shortcut: Shortcut) -> Vec<String> {
    chord(app, shortcut).map(|c| c.caps()).unwrap_or_default()
}

/// `ShortcutKeys`: one hint for these, folded where they share modifiers.
/// Empty where none is bound. For [`ui_kit::Tip::keys`] and [`ui_kit::shortcut_keys`].
pub fn hint(app: &App, shortcuts: &[Shortcut]) -> ui_kit::Caps {
    ui_kit::fold(&shortcuts.iter().map(|s| keycaps(app, *s)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests;
