//! Every chord the app binds, in one place (`lib/shortcuts.ts`).
//!
//! A part asks [`pressed`] rather than reading keys itself, so a rebinding made
//! in Settings reaches it. `mod` is ⌘ on a Mac and Ctrl elsewhere.

use rune::{Chord, ChordKey, ChordMod, KeyEvent, KeyPlatform, Tx};

use crate::App;

macro_rules! shortcuts {
    ($($name:ident $id:literal $label:literal $chord:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Shortcut { $($name),* }

        /// Each with the id a rebinding is stored under, its name, and its default.
        pub const SHORTCUTS: &[(Shortcut, &str, &str, &str)] = &[$((Shortcut::$name, $id, $label, $chord)),*];
    };
}

shortcuts! {
    SessionNew "session.new" "New task" "mod+n";
    SessionPrev "session.prev" "Previous session" "mod+shift+up";
    SessionNext "session.next" "Next session" "mod+shift+down";
    GroupPrev "group.prev" "Previous project" "mod+alt+up";
    GroupNext "group.next" "Next project" "mod+alt+down";
    FilterPrev "filter.prev" "Previous project filter" "mod+alt+left";
    FilterNext "filter.next" "Next project filter" "mod+alt+right";
    Search "search" "Search sessions" "mod+f";
    TabClose "tab.close" "Close tab or pane" "mod+w";
    SidebarToggle "sidebar.toggle" "Toggle sidebar" "mod+b";
    PanelToggle "panel.toggle" "Toggle right panel" "mod+e";
    PanelSide "panel.side" "Move panel to the other side" "mod+alt+e";
    PanelTabPrev "panel.tab.prev" "Previous panel tab" "mod+alt+[";
    PanelTabNext "panel.tab.next" "Next panel tab" "mod+alt+]";
    PanelRefresh "panel.refresh" "Refresh panel or reload page" "mod+r";
    BrowserNewTab "browser.newTab" "New browser tab" "mod+t";
    DocSave "doc.save" "Save doc" "mod+s";
    SubtabPrev "subtab.prev" "Previous tab in the view or panel" "mod+shift+left";
    SubtabNext "subtab.next" "Next tab in the view or panel" "mod+shift+right";
    TabPrev "tab.prev" "Previous tab" "mod+shift+[";
    TabNext "tab.next" "Next tab" "mod+shift+]";
    TabReopen "tab.reopen" "Reopen closed tab" "mod+shift+t";
    ChatBottom "chat.bottom" "Scroll chat to bottom" "mod+down";
    IssuesOpen "issues.open" "Open issues" "mod+i";
    PullsOpen "pulls.open" "Open pull requests" "mod+p";
    IssuesSearch "issues.search" "Search issues or pull requests" "mod+shift+f";
    Dictate "dictate" "Dictate" "mod+d";
    Attach "attach" "Attach files" "mod+alt+o";
    ModelNext "model.next" "Next model" "shift+tab";
    MentionKind "mention.kind" "Switch issues and pull requests in the # menu" "shift+tab";
    EffortNext "effort.next" "Next effort level" "mod+shift+e";
    ComposerFast "composer.fast" "Toggle fast mode" "mod+shift+f";
    HarnessNext "harness.next" "Next agent" "mod+shift+a";
    WorktreeToggle "worktree.toggle" "Toggle worktree" "mod+shift+t";
    ProjectNext "project.next" "Next project in picker" "mod+shift+p";
    ServerNext "server.next" "Next server in picker" "mod+shift+s";
    QueueSend "queue.send" "Send queued prompts now" "mod+enter";
    ComposerDraft "composer.draft" "Save as draft" "mod+s";
    AgentUpdate "agent.update" "Update the agent's CLI" "mod+u";
    NoticeTake "notice.take" "Open the notification" "mod+g";
    NoticeDelete "notice.delete" "Delete worktree from notification" "mod+shift+d";
    Settings "settings" "Settings" "mod+comma";
    ThemeNext "theme.next" "Next theme" "mod+alt+t";
    ModeToggle "mode.toggle" "Toggle light and dark" "mod+alt+l";
    ZoomIn "zoom.in" "Zoom in" "mod+equal";
    ZoomOut "zoom.out" "Zoom out" "mod+minus";
    ZoomReset "zoom.reset" "Actual size" "mod+0";
}

/// Its chord now, or `None` where the reader unbound it.
pub fn chord(app: &App, shortcut: Shortcut) -> Option<Chord> {
    let (_, id, _, default) = SHORTCUTS[shortcut as usize];
    match app.prefs.get("ade.shortcuts").and_then(|all| all.get(id)) {
        Some(serde_json::Value::Null) => None,
        // One that no longer reads is as good as never set.
        Some(own) => own
            .as_str()
            .and_then(|own| Chord::parse(own).ok())
            .or_else(|| Chord::parse(default).ok()),
        None => Chord::parse(default).ok(),
    }
}

/// What still fires while Settings covers the app: these act on the whole of it,
/// where the rest act on a task or a view nobody can see (`useHotkey.ts`).
const APP_WIDE: [Shortcut; 7] = [
    Shortcut::Settings,
    Shortcut::ThemeNext,
    Shortcut::ModeToggle,
    Shortcut::PanelSide,
    Shortcut::ZoomIn,
    Shortcut::ZoomOut,
    Shortcut::ZoomReset,
];

/// Whether `key` is that shortcut, and it may act now.
pub fn pressed(app: &App, shortcut: Shortcut, key: &KeyEvent, tx: &Tx) -> bool {
    if app.nav.settings_open() && !APP_WIDE.contains(&shortcut) {
        return false;
    }
    chord(app, shortcut).is_some_and(|c| c.matches_tx(key, tx))
}

/// What the reader calls it.
pub fn label(shortcut: Shortcut) -> &'static str {
    SHORTCUTS[shortcut as usize].2
}

/// The caps a tooltip or a menu draws for it, in the app's own order.
pub fn keycaps(app: &App, shortcut: Shortcut) -> Vec<String> {
    let Some(chord) = chord(app, shortcut) else {
        return Vec::new();
    };
    let mac = cfg!(target_os = "macos");
    let mods = [
        (ChordMod::Primary, if mac { "⌘" } else { "Ctrl" }),
        (ChordMod::Alt, if mac { "⌥" } else { "Alt" }),
        // Spelled out: beside an arrow, ⇧ reads as a third arrow.
        (ChordMod::Shift, "Shift"),
    ];
    let mut caps: Vec<String> = mods
        .iter()
        .filter(|(m, _)| chord.has(*m))
        .map(|(_, l)| l.to_string())
        .collect();
    caps.push(match chord.key() {
        ChordKey::Up => "↑".into(),
        ChordKey::Down => "↓".into(),
        ChordKey::Left => "←".into(),
        ChordKey::Right => "→".into(),
        ChordKey::Enter => "⏎".into(),
        ChordKey::Escape => "Esc".into(),
        ChordKey::Backspace => "⌫".into(),
        ChordKey::Delete => "⌦".into(),
        // As the DOM names them, which is what React draws.
        ChordKey::PageUp => "PageUp".into(),
        ChordKey::PageDown => "PageDown".into(),
        ChordKey::PrintScreen => "PrintScreen".into(),
        ChordKey::ContextMenu => "ContextMenu".into(),
        _ => {
            let bare = Chord::new(chord.key()).label_on(KeyPlatform::Linux);
            if bare.chars().count() == 1 {
                bare.to_uppercase()
            } else {
                bare
            }
        }
    });
    caps
}

/// `ShortcutKeys`: one hint for these, folded where they share modifiers.
/// Empty where none is bound. For [`ui_kit::Tip::keys`] and [`ui_kit::shortcut_keys`].
pub fn hint(app: &App, shortcuts: &[Shortcut]) -> ui_kit::Caps {
    ui_kit::fold(&shortcuts.iter().map(|s| keycaps(app, *s)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods};
    use serde_json::json;

    use super::*;

    #[test]
    fn every_default_parses_and_sits_at_its_own_place() {
        for (i, (shortcut, id, _, default)) in SHORTCUTS.iter().enumerate() {
            assert_eq!(*shortcut as usize, i, "{id}");
            assert!(Chord::parse(default).is_ok(), "{id}: {default}");
        }
    }

    #[test]
    fn a_chord_that_no_longer_reads_is_the_default_and_null_is_none() {
        let mut app = App::bare();
        app.prefs.set(
            "ade.shortcuts",
            serde_json::json!({ "search": "mod+", "settings": null }),
        );
        assert_eq!(chord(&app, Shortcut::Search), Chord::parse("mod+f").ok());
        assert_eq!(chord(&app, Shortcut::Settings), None);
    }

    /// `SHARED_CHORDS`: pairs never on screen together, or where one takes the key first.
    #[test]
    fn only_the_known_pairs_share_a_default() {
        let known = [
            ("issues.search", "composer.fast"),
            ("doc.save", "composer.draft"),
            ("tab.reopen", "worktree.toggle"),
            ("model.next", "mention.kind"),
        ];
        for (i, a) in SHORTCUTS.iter().enumerate() {
            for b in &SHORTCUTS[i + 1..] {
                assert!(
                    a.3 != b.3 || known.contains(&(a.1, b.1)),
                    "{} and {} share {}",
                    a.1,
                    b.1,
                    a.3
                );
            }
        }
    }

    #[test]
    fn caps_read_as_the_app_draws_them() {
        let app = App::bare();
        let caps = |s| keycaps(&app, s).join(" ");
        let m = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        assert_eq!(caps(Shortcut::SessionNew), format!("{m} N"));
        assert_eq!(caps(Shortcut::SessionPrev), format!("{m} Shift ↑"));
        assert_eq!(caps(Shortcut::Settings), format!("{m} ,"));
    }

    #[test]
    fn a_pair_with_the_same_modifiers_folds_into_one_cap() {
        let mut app = App::bare();
        let pair = [Shortcut::PanelTabPrev, Shortcut::PanelTabNext];
        let runs = hint(&app, &pair);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].last().unwrap(), "[\u{2009}]");
        app.prefs
            .set("ade.shortcuts", serde_json::json!({ "panel.tab.prev": "mod+k" }));
        assert_eq!(hint(&app, &pair).len(), 2);
        app.prefs
            .set("ade.shortcuts", serde_json::json!({ "panel.tab.prev": null }));
        assert_eq!(hint(&app, &pair)[0].last().unwrap(), "]");
    }

    #[test]
    fn settings_silences_every_chord_but_the_app_wide_ones() {
        let mut app = App::bare();
        let tx = Tx::default();
        let key = KeyEvent {
            key: Key::Down,
            mods: Mods {
                cmd: true,
                shift: true,
                ..Mods::default()
            },
        };
        app.prefs
            .set("ade.shortcuts", json!({ "theme.next": "mod+shift+down" }));
        assert!(pressed(&app, Shortcut::SessionNext, &key, &tx));
        app.nav.settings = Some("about");
        assert!(!pressed(&app, Shortcut::SessionNext, &key, &tx));
        assert!(pressed(&app, Shortcut::ThemeNext, &key, &tx));
    }
}
