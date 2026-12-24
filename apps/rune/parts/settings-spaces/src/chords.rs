//! Rebinding: what a keystroke records as, who already holds a chord, and the
//! rows that are one modifier set over a run of digits (`lib/shortcuts.ts`,
//! `hooks/useShortcuts.ts`, `lib/digitChords.ts`).

use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Mods, PhysicalKeyCode};
use serde_json::{Map, Value, json};
use ui_base::{App, SHORTCUTS, Shortcut};

const MAC: bool = cfg!(target_os = "macos");
/// Rebindings by id. `null` is a row the reader unbound, which no later build may bind again.
const OWN: &str = "ade.shortcuts";
const OWN_DIGITS: &str = "ade.digitChords";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    General,
    Sessions,
    Panels,
    Composer,
    Notifications,
}

impl Group {
    /// In the order the tab draws them.
    pub const ALL: [Group; 5] = [
        Group::General,
        Group::Sessions,
        Group::Panels,
        Group::Composer,
        Group::Notifications,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Group::General => "General",
            Group::Sessions => "Sessions",
            Group::Panels => "Panels and views",
            Group::Composer => "Composer",
            Group::Notifications => "Notifications",
        }
    }
}

/// The group a shortcut is listed under. No catch-all, so a new one must choose.
pub fn group(shortcut: Shortcut) -> Group {
    use Shortcut::*;
    match shortcut {
        SessionNew | SessionPrev | SessionNext | GroupPrev | GroupNext | FilterPrev | FilterNext | Search
        | TabClose => Group::Sessions,
        SidebarToggle | PanelToggle | PanelSide | PanelTabPrev | PanelTabNext | PanelRefresh | BrowserNewTab
        | DocSave | SubtabPrev | SubtabNext | TabPrev | TabNext | TabReopen | ChatBottom | IssuesOpen | PullsOpen
        | IssuesSearch => Group::Panels,
        Dictate | Attach | ModelNext | MentionKind | EffortNext | ComposerFast | HarnessNext | WorktreeToggle
        | ProjectNext | ServerNext | QueueSend | ComposerDraft | AgentUpdate => Group::Composer,
        NoticeTake | NoticeDelete => Group::Notifications,
        Settings | ThemeNext | ModeToggle | ZoomIn | ZoomOut | ZoomReset => Group::General,
    }
}

/// Pairs never on screen together, or where one takes the key first.
const SHARED: [(Shortcut, Shortcut); 4] = [
    (Shortcut::IssuesSearch, Shortcut::ComposerFast),
    (Shortcut::DocSave, Shortcut::ComposerDraft),
    (Shortcut::TabReopen, Shortcut::WorktreeToggle),
    (Shortcut::MentionKind, Shortcut::ModelNext),
];

fn may_share(a: Shortcut, b: Shortcut) -> bool {
    SHARED.iter().any(|&(x, y)| (x, y) == (a, b) || (y, x) == (a, b))
}

/// What the platform or a text field already means something by. ⌘W is the app's
/// own: the menu ships no Close Window to claim it.
const RESERVED: [&str; 7] = ["mod+q", "mod+a", "mod+x", "mod+c", "mod+v", "mod+z", "mod+shift+z"];

pub fn is_reserved(chord: Chord) -> bool {
    RESERVED.iter().any(|r| Chord::parse(r).is_ok_and(|r| r == chord))
}

fn id(shortcut: Shortcut) -> &'static str {
    SHORTCUTS[shortcut as usize].1
}

fn default_chord(shortcut: Shortcut) -> Chord {
    Chord::parse(SHORTCUTS[shortcut as usize].3).expect("base tests that every default parses")
}

/// The key as the layout types it with nothing held, where that is a plain
/// character; else the one printed there on a US keyboard.
fn unmodified(base: Option<char>, physical: Option<PhysicalKeyCode>) -> Option<char> {
    base.filter(char::is_ascii).or_else(|| us_char(physical?))
}

fn us_char(key: PhysicalKeyCode) -> Option<char> {
    // Named by its DOM code: "KeyO", "Digit1".
    let name = format!("{key:?}");
    let last = name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit"))?;
    let c = last.chars().next()?.to_ascii_lowercase();
    (last.len() == 1).then_some(c)
}

/// The chord a keystroke asks for, or `None` for one that cannot be a chord.
///
/// A bare printable, shifted or not, is refused: the recorder is a button, and
/// typing `a` into it must not bind `a`. Keys that are not characters take
/// Shift as a modifier, which is what keeps Shift+Tab bindable and Tab not.
pub fn chord_from_key(key: &KeyEvent, base: Option<char>, physical: Option<PhysicalKeyCode>) -> Option<Chord> {
    let Mods { shift, alt, .. } = key.mods;
    let meta = key.mods.cmd || key.mods.ctrl || key.mods.logo;
    let typed = match &key.key {
        Key::Text(t) => {
            let mut chars = t.chars();
            Some(chars.next().filter(|_| chars.next().is_none())?)
        }
        Key::Command(c) => Some(*c),
        _ => None,
    };
    let key = match (typed, &key.key) {
        (Some(c), _) => {
            if !meta && !alt {
                return None;
            }
            // Option rewrites the character on a Mac: ⌥O types "ø".
            ChordKey::Char(if alt {
                unmodified(base, physical).unwrap_or(c)
            } else {
                c
            })
        }
        (None, key) => {
            if !meta && !alt && !shift {
                return None;
            }
            match key {
                Key::Enter => ChordKey::Enter,
                Key::Tab => ChordKey::Tab,
                Key::Backspace => ChordKey::Backspace,
                Key::Delete => ChordKey::Delete,
                Key::Insert => ChordKey::Insert,
                Key::Home => ChordKey::Home,
                Key::End => ChordKey::End,
                Key::PageUp => ChordKey::PageUp,
                Key::PageDown => ChordKey::PageDown,
                Key::Left => ChordKey::Left,
                Key::Right => ChordKey::Right,
                Key::Up => ChordKey::Up,
                Key::Down => ChordKey::Down,
                Key::Function(n) => ChordKey::Function(*n),
                Key::ContextMenu => ChordKey::ContextMenu,
                Key::PrintScreen => ChordKey::PrintScreen,
                Key::Pause => ChordKey::Pause,
                _ => return None,
            }
        }
    };
    let held = [
        (meta, ChordMod::Primary),
        (alt, ChordMod::Alt),
        (shift, ChordMod::Shift),
    ];
    let held = held.iter().filter(|(on, _)| *on);
    Some(held.fold(Chord::new(key), |chord, (_, m)| chord.with(*m)))
}

/// Which other shortcut answers to `chord` now.
pub fn holder_of(app: &App, chord: Chord, except: Option<Shortcut>) -> Option<Shortcut> {
    SHORTCUTS.iter().map(|s| s.0).find(|&s| {
        except.is_none_or(|e| e != s && !may_share(e, s))
            && ui_base::chord(app, s).is_some_and(|held| held.same_keys(&chord, KeyPlatform::current()))
    })
}

fn own(app: &App, key: &str) -> Map<String, Value> {
    app.prefs
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn save(app: &mut App, key: &str, held: Map<String, Value>) {
    // An empty record and none at all read the same.
    let held = if held.is_empty() {
        Value::Null
    } else {
        Value::Object(held)
    };
    app.prefs.set(key, held);
}

/// Whether the reader has rebound or unbound this one. An entry that no longer
/// reads as a chord counts as never set, which is how it draws.
pub fn is_own(app: &App, shortcut: Shortcut) -> bool {
    let own = app.prefs.get(OWN).and_then(|all| all.get(id(shortcut)));
    own.is_some_and(|v| v.is_null() || v.as_str().is_some_and(|c| Chord::parse(c).is_ok()))
}

/// What a row had before its default moved, or `None` for one that is new. A
/// reader may hold the new default already, and only this build chose the other.
const PREVIOUS_DEFAULTS: [(Shortcut, Option<&str>); 10] = [
    (Shortcut::PanelTabPrev, Some("mod+shift+[")),
    (Shortcut::PanelTabNext, Some("mod+shift+]")),
    (Shortcut::TabPrev, None),
    (Shortcut::TabNext, None),
    (Shortcut::TabReopen, None),
    (Shortcut::ModeToggle, None),
    (Shortcut::AgentUpdate, None),
    (Shortcut::ServerNext, None),
    (Shortcut::MentionKind, None),
    (Shortcut::PullsOpen, Some("mod+shift+i")),
];

/// Puts a row whose default moved back where it was, wherever the new default
/// is a chord the reader has already bound to something else. Where the old one
/// is taken too, the row is unbound rather than left colliding.
pub fn yield_moved_defaults(app: &mut App) {
    for (shortcut, ..) in SHORTCUTS {
        let Some((_, previous)) = PREVIOUS_DEFAULTS.iter().find(|(s, _)| s == shortcut) else {
            continue;
        };
        if is_own(app, *shortcut) || holder_of(app, default_chord(*shortcut), Some(*shortcut)).is_none() {
            continue;
        }
        let previous = previous.and_then(|c| Chord::parse(c).ok());
        match previous.filter(|c| holder_of(app, *c, Some(*shortcut)).is_none()) {
            Some(chord) => set_chord(app, *shortcut, chord),
            None => clear_chord(app, *shortcut),
        }
    }
}

/// Binds it, or forgets the rebinding where `chord` is the default again.
pub fn set_chord(app: &mut App, shortcut: Shortcut, chord: Chord) {
    let mut held = own(app, OWN);
    if chord == default_chord(shortcut) {
        held.remove(id(shortcut));
    } else {
        held.insert(id(shortcut).into(), chord.to_string().into());
    }
    save(app, OWN, held);
}

/// Leaves the action with no chord at all.
pub fn clear_chord(app: &mut App, shortcut: Shortcut) {
    let mut held = own(app, OWN);
    held.insert(id(shortcut).into(), Value::Null);
    save(app, OWN, held);
}

/// Puts the default back, or answers who has since been moved onto it.
pub fn reset_chord(app: &mut App, shortcut: Shortcut) -> Result<(), Shortcut> {
    if let Some(by) = holder_of(app, default_chord(shortcut), Some(shortcut)) {
        return Err(by);
    }
    let mut held = own(app, OWN);
    held.remove(id(shortcut));
    save(app, OWN, held);
    Ok(())
}

/// Every row, digits included, back to what this build ships.
pub fn reset_all(app: &mut App) {
    app.prefs.set(OWN, Value::Null);
    app.prefs.set(OWN_DIGITS, Value::Null);
}

/// Whether anything has left its default.
pub fn any_own(app: &App) -> bool {
    let digits = app.prefs.get(OWN_DIGITS);
    SHORTCUTS.iter().any(|s| is_own(app, s.0))
        || DIGIT_ROWS
            .iter()
            .any(|r| digits.is_some_and(|all| all[r.id].is_object()))
}

/// A modifier set held on its own. Not a [`Chord`]: that has one accelerator,
/// where ⌃ alone must be told from ⌘.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Held {
    const NONE: Held = Held {
        meta: false,
        ctrl: false,
        alt: false,
        shift: false,
    };
    /// The platform's own accelerator.
    pub const ACCEL: Held = Held {
        meta: MAC,
        ctrl: !MAC,
        ..Held::NONE
    };

    pub fn of(mods: Mods) -> Held {
        Held {
            meta: if MAC { mods.cmd || mods.logo } else { mods.logo },
            ctrl: mods.ctrl || (!MAC && mods.cmd),
            alt: mods.alt,
            shift: mods.shift,
        }
    }

    pub fn any(self) -> bool {
        self != Held::NONE
    }

    /// Shift alone types `!@#`, and nothing held is typing digits.
    pub fn usable(self) -> bool {
        self.meta || self.ctrl || self.alt
    }

    pub fn and(self, more: Held) -> Held {
        Held {
            meta: self.meta || more.meta,
            ctrl: self.ctrl || more.ctrl,
            alt: self.alt || more.alt,
            shift: self.shift || more.shift,
        }
    }

    /// Its caps, in the order every other chord draws them.
    pub fn caps(self) -> Vec<String> {
        let caps = [
            (self.meta, if MAC { "⌘" } else { "Win" }),
            (self.ctrl, if MAC { "⌃" } else { "Ctrl" }),
            (self.alt, if MAC { "⌥" } else { "Alt" }),
            (self.shift, "Shift"),
        ];
        caps.iter()
            .filter(|(on, _)| *on)
            .map(|(_, cap)| cap.to_string())
            .collect()
    }
}

/// One modifier set over many digits: a single row, not one per digit.
#[derive(Debug, PartialEq)]
pub struct DigitRow {
    pub id: &'static str,
    pub label: &'static str,
    pub group: Group,
    /// How many digits it takes: 9 is 1–9, 10 adds 0 as the tenth.
    pub slots: usize,
    pub default: Held,
}

pub const DIGIT_ROWS: [DigitRow; 3] = [
    // Alt, not Ctrl: off a Mac that is `tab.pick`'s, and on one a tap of ⌃ is Dray Island's.
    DigitRow {
        id: "session.jump",
        label: "Jump to session",
        group: Group::Sessions,
        slots: 10,
        default: Held {
            alt: true,
            ..Held::NONE
        },
    },
    DigitRow {
        id: "pane.focus",
        label: "Focus pane",
        group: Group::Sessions,
        slots: 9,
        default: Held {
            alt: true,
            ..Held::ACCEL
        },
    },
    DigitRow {
        id: "tab.pick",
        label: "Go to tab (9 is the last)",
        group: Group::Panels,
        slots: 9,
        default: Held::ACCEL,
    },
];

impl DigitRow {
    /// The modifiers it answers to now.
    pub fn held(&self, app: &App) -> Held {
        let own = app.prefs.get(OWN_DIGITS).and_then(|all| all.get(self.id));
        own.filter(|v| v.is_object()).map_or(self.default, |v| {
            let on = |k: &str| v[k].as_bool().unwrap_or(false);
            Held {
                meta: on("meta"),
                ctrl: on("ctrl"),
                alt: on("alt"),
                shift: on("shift"),
            }
        })
    }

    /// `None`, or its default, forgets the rebinding.
    pub fn set(&self, app: &mut App, next: Option<Held>) {
        let mut all = own(app, OWN_DIGITS);
        match next.filter(|h| *h != self.default) {
            Some(h) => all.insert(
                self.id.into(),
                json!({ "meta": h.meta, "ctrl": h.ctrl, "alt": h.alt, "shift": h.shift }),
            ),
            None => all.remove(self.id),
        };
        save(app, OWN_DIGITS, all);
    }

    pub fn caps(&self, app: &App) -> Vec<String> {
        let mut caps = self.held(app).caps();
        caps.push(if self.slots == 10 {
            "1–0".into()
        } else {
            format!("1–{}", self.slots)
        });
        caps
    }
}

/// The slot a digit key names, 0-based.
fn digit_slot(c: char) -> Option<usize> {
    c.to_digit(10).map(|d| if d == 0 { 9 } else { d as usize - 1 })
}

/// The digit a US keyboard types this with, shifted or not. A shifted digit is
/// recorded as it was typed, `!` for 1.
fn digit_of(c: char) -> Option<char> {
    if c.is_ascii_digit() {
        return Some(c);
    }
    let at = ")!@#$%^&*(".find(c)?;
    char::from_digit(at as u32, 10)
}

/// The ordinary shortcut bound on exactly these modifiers and this slot's
/// digit, which wins it. Only the accelerator alone can say one.
pub fn registry_holder(app: &App, held: Held, slot: usize) -> Option<Shortcut> {
    let accel = held.meta != held.ctrl && (held.meta, held.ctrl) == (MAC, !MAC);
    if !accel {
        return None;
    }
    SHORTCUTS.iter().map(|s| s.0).find(|&s| {
        ui_base::chord(app, s).is_some_and(|c| {
            c.has(ChordMod::Primary)
                && c.has(ChordMod::Shift) == held.shift
                && c.has(ChordMod::Alt) == held.alt
                && matches!(c.key(), ChordKey::Char(c) if digit_of(c).and_then(digit_slot) == Some(slot))
        })
    })
}

/// Who already answers these modifiers with one of the first `slots` digits.
pub fn digit_clash(app: &App, held: Held, slots: usize, except: &DigitRow) -> Option<&'static str> {
    let row = DIGIT_ROWS.iter().find(|r| *r != except && r.held(app) == held);
    row.map(|r| r.label).or_else(|| {
        (0..slots)
            .find_map(|slot| registry_holder(app, held, slot))
            .map(ui_base::label)
    })
}

/// The digit row an ordinary chord would land on. A recorded accelerator is ⌘
/// or ⌃ alike, so the keys really held are checked beside the one it is stored as.
pub fn digit_row_for(
    app: &App,
    key: &KeyEvent,
    physical: Option<PhysicalKeyCode>,
    chord: Chord,
) -> Option<&'static DigitRow> {
    let digit = match (physical, chord.key()) {
        (Some(p), _) => us_char(p)?,
        (None, ChordKey::Char(c)) => digit_of(c)?,
        _ => return None,
    };
    let slot = digit_slot(digit)?;
    let accel = chord.has(ChordMod::Primary);
    let stored = Held {
        meta: MAC && accel,
        ctrl: !MAC && accel,
        alt: chord.has(ChordMod::Alt),
        shift: chord.has(ChordMod::Shift),
    };
    DIGIT_ROWS
        .iter()
        .find(|r| slot < r.slots && [stored, Held::of(key.mods)].contains(&r.held(app)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: &str, base: Option<char>, physical: Option<PhysicalKeyCode>) -> Option<Chord> {
        chord_from_key(&KeyEvent { key, mods: held(mods) }, base, physical)
    }

    fn held(names: &str) -> Mods {
        let has = |n| names.contains(n);
        Mods {
            shift: has("shift"),
            cmd: has("mod"),
            alt: has("alt"),
            ctrl: has("mod") && !MAC,
            logo: has("mod") && MAC,
        }
    }

    fn text(s: &str) -> Key {
        Key::Text(s.into())
    }

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn shares_a_default_only_where_the_exception_says_so() {
        for (a, ..) in SHORTCUTS {
            for (b, ..) in SHORTCUTS {
                let same = a != b && default_chord(*a) == default_chord(*b);
                assert_eq!(same, may_share(*a, *b), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn ships_no_default_the_tab_would_refuse() {
        for (s, ..) in SHORTCUTS {
            assert!(!is_reserved(default_chord(*s)), "{s:?}");
        }
    }

    #[test]
    fn keeps_quit_and_the_editing_set_and_nothing_wider() {
        for (c, reserved) in [
            ("mod+q", true),
            ("mod+c", true),
            ("mod+shift+z", true),
            ("mod+alt+w", false),
            ("mod+w", false),
            ("mod+shift+c", false),
        ] {
            assert_eq!(is_reserved(chord(c)), reserved, "{c}");
        }
    }

    #[test]
    fn refuses_a_bare_printable_shifted_or_not() {
        assert_eq!(press(text("a"), "", None, None), None);
        assert_eq!(press(text("A"), "shift", None, None), None);
    }

    #[test]
    fn takes_a_key_that_is_no_character_under_shift_never_bare() {
        assert_eq!(press(Key::Tab, "shift", None, None), Some(chord("shift+tab")));
        assert_eq!(press(Key::Tab, "", None, None), None);
        assert_eq!(press(Key::Down, "", None, None), None);
    }

    #[test]
    fn reads_the_letter_off_the_key_itself_under_option() {
        let o = Some(PhysicalKeyCode::KeyO);
        assert_eq!(press(text("ø"), "mod+alt", None, o), Some(chord("mod+alt+o")));
        assert_eq!(
            press(Key::Command('ø'), "mod+alt", Some('o'), o),
            Some(chord("mod+alt+o"))
        );
    }

    #[test]
    fn a_shifted_bracket_is_the_bracket() {
        assert_eq!(
            press(Key::Command('{'), "mod+shift", Some('['), None),
            Some(chord("mod+shift+["))
        );
    }

    #[test]
    fn a_shifted_digit_stays_as_typed_and_reads_back() {
        let c = press(Key::Command('!'), "mod+shift", Some('1'), None).unwrap();
        assert_eq!(c.key(), ChordKey::Char('!'));
        assert_eq!(Chord::parse(&c.to_string()).unwrap(), c);
    }

    #[test]
    fn ignores_a_modifier_pressed_alone_and_escape() {
        let modifier = Key::Modifier {
            modifier: rune::Modifier::SuperLeft,
            pressed: true,
        };
        assert_eq!(press(modifier, "mod", None, None), None);
        assert_eq!(press(Key::Escape, "shift", None, None), None);
    }

    #[test]
    fn an_unbound_action_has_no_chord_and_frees_the_one_it_held() {
        let mut app = App::bare();
        let search = default_chord(Shortcut::Search);
        assert_eq!(holder_of(&app, search, None), Some(Shortcut::Search));
        clear_chord(&mut app, Shortcut::Search);
        assert_eq!(ui_base::chord(&app, Shortcut::Search), None);
        assert_eq!(holder_of(&app, search, None), None);
        assert!(is_own(&app, Shortcut::Search));
        assert!(!is_own(&app, Shortcut::SessionNew));
    }

    #[test]
    fn a_reset_undoes_an_unbinding() {
        let mut app = App::bare();
        clear_chord(&mut app, Shortcut::Search);
        assert_eq!(reset_chord(&mut app, Shortcut::Search), Ok(()));
        assert_eq!(
            ui_base::chord(&app, Shortcut::Search),
            Some(default_chord(Shortcut::Search))
        );
        assert!(!any_own(&app));
    }

    #[test]
    fn a_reset_names_whoever_took_the_default() {
        let mut app = App::bare();
        set_chord(&mut app, Shortcut::Search, chord("mod+j"));
        set_chord(&mut app, Shortcut::Dictate, chord("mod+f"));
        assert_eq!(reset_chord(&mut app, Shortcut::Search), Err(Shortcut::Dictate));
        assert_eq!(ui_base::chord(&app, Shortcut::Search), Some(chord("mod+j")));
    }

    /// ⌘⇧T is both rows' default, on screens never shown together.
    #[test]
    fn a_row_resets_onto_a_chord_its_partner_holds() {
        let mut app = App::bare();
        clear_chord(&mut app, Shortcut::WorktreeToggle);
        assert_eq!(reset_chord(&mut app, Shortcut::WorktreeToggle), Ok(()));
    }

    #[test]
    fn recording_the_default_forgets_the_rebinding() {
        let mut app = App::bare();
        clear_chord(&mut app, Shortcut::Search);
        set_chord(&mut app, Shortcut::Search, default_chord(Shortcut::Search));
        assert!(!any_own(&app));
    }

    /// The next launch reads what this one saved.
    #[test]
    fn an_unbinding_survives_a_reload() {
        let mut app = App::bare();
        clear_chord(&mut app, Shortcut::Search);
        let saved = app.prefs.get(OWN).cloned().unwrap();
        let mut next = App::bare();
        next.prefs.set(OWN, saved);
        yield_moved_defaults(&mut next);
        assert_eq!(ui_base::chord(&next, Shortcut::Search), None);
        assert_eq!(
            ui_base::chord(&next, Shortcut::SessionNew),
            Some(default_chord(Shortcut::SessionNew))
        );
    }

    /// An app launched on these rebindings.
    fn launched(own: Value) -> App {
        let mut app = App::bare();
        app.prefs.set(OWN, own);
        yield_moved_defaults(&mut app);
        app
    }

    #[test]
    fn leaves_a_store_with_nothing_in_the_way_untouched() {
        let own = json!({ "search": "mod+j" });
        assert_eq!(launched(own.clone()).prefs.get(OWN), Some(&own));
        assert_eq!(launched(Value::Null).prefs.get(OWN), None);
    }

    #[test]
    fn unbinds_a_moved_row_whose_old_chord_is_taken_now() {
        let app = launched(json!({ "search": "mod+alt+[" }));
        assert_eq!(ui_base::chord(&app, Shortcut::Search), Some(chord("mod+alt+[")));
        assert_eq!(ui_base::chord(&app, Shortcut::PanelTabPrev), None);
    }

    #[test]
    fn puts_a_moved_row_back_on_its_old_chord_where_that_is_free() {
        let app = launched(json!({ "search": "mod+alt+[", "tab.prev": "mod+j" }));
        assert_eq!(ui_base::chord(&app, Shortcut::PanelTabPrev), Some(chord("mod+shift+[")));
    }

    #[test]
    fn unbinds_a_new_row_whose_default_the_reader_already_holds_and_saves_it() {
        let app = launched(json!({ "search": "mod+alt+l" }));
        let saved = json!({ "search": "mod+alt+l", "mode.toggle": null });
        assert_eq!(app.prefs.get(OWN), Some(&saved));
        assert_eq!(ui_base::chord(&app, Shortcut::ModeToggle), None);
    }

    /// A renamed shortcut's stale entry must not offer a reset that changes nothing.
    #[test]
    fn an_entry_that_no_longer_reads_counts_as_never_set() {
        let mut app = App::bare();
        app.prefs
            .set(OWN, json!({ "gone": "mod+j", "search": "mod+", "settings": 4 }));
        assert!(!any_own(&app));
        assert_eq!(
            ui_base::chord(&app, Shortcut::Search),
            Some(default_chord(Shortcut::Search))
        );
        app.prefs.set(OWN, json!({ "search": null }));
        assert!(any_own(&app));
    }

    #[test]
    fn digits_map_to_slots_and_letters_to_none() {
        let slot = |k| us_char(k).and_then(digit_slot);
        assert_eq!(slot(PhysicalKeyCode::Digit1), Some(0));
        assert_eq!(slot(PhysicalKeyCode::Digit9), Some(8));
        assert_eq!(slot(PhysicalKeyCode::Digit0), Some(9));
        assert_eq!(slot(PhysicalKeyCode::Numpad1), None);
        assert_eq!(slot(PhysicalKeyCode::KeyA), None);
    }

    #[test]
    fn a_superset_is_another_set_and_shift_alone_is_none() {
        assert_ne!(Held::of(held("mod+alt")), Held::of(held("alt")));
        assert!(!Held::of(held("shift")).usable());
        assert!(!Held::NONE.usable());
        assert!(Held::of(held("mod+shift")).usable());
        assert_eq!(Held::of(held("mod")), Held::ACCEL);
    }

    /// ⌘0 is "Actual size". The same chord's other accelerator is left to a digit row.
    #[test]
    fn hands_a_digit_to_the_shortcut_on_the_exact_accelerator() {
        let app = App::bare();
        let other = Held {
            meta: !MAC,
            ctrl: MAC,
            ..Held::NONE
        };
        assert_eq!(registry_holder(&app, Held::ACCEL, 9), Some(Shortcut::ZoomReset));
        assert_eq!(registry_holder(&app, other, 9), None);
        assert_eq!(registry_holder(&app, DIGIT_ROWS[0].default, 9), None);
    }

    #[test]
    fn finds_a_shifted_digit_by_the_key_that_types_it() {
        let mut app = App::bare();
        set_chord(&mut app, Shortcut::Search, chord("mod+shift+!"));
        let shifted = Held {
            shift: true,
            ..Held::ACCEL
        };
        assert_eq!(registry_holder(&app, shifted, 0), Some(Shortcut::Search));
        assert_eq!(digit_clash(&app, shifted, 9, &DIGIT_ROWS[0]), Some("Search sessions"));
    }

    #[test]
    fn a_digit_row_refuses_what_another_holds() {
        let app = App::bare();
        assert_eq!(
            digit_clash(&app, Held::ACCEL, 10, &DIGIT_ROWS[0]),
            Some("Go to tab (9 is the last)")
        );
        assert_eq!(digit_clash(&app, DIGIT_ROWS[0].default, 10, &DIGIT_ROWS[0]), None);
    }

    #[test]
    fn a_chord_landing_on_a_digit_row_is_found() {
        let app = App::bare();
        let row = |key: Key, mods: &str, physical| {
            let ev = KeyEvent { key, mods: held(mods) };
            let c = chord_from_key(&ev, None, physical).unwrap();
            digit_row_for(&app, &ev, physical, c).map(|r| r.id)
        };
        assert_eq!(row(Key::Command('5'), "mod", None), Some("tab.pick"));
        assert_eq!(
            row(text("¡"), "alt", Some(PhysicalKeyCode::Digit1)),
            Some("session.jump")
        );
        // Tabs are 1–9; the tenth is free there.
        assert_eq!(row(Key::Command('0'), "mod", None), None);
        assert_eq!(row(Key::Command('j'), "mod", None), None);
    }
}
