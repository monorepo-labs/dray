//! The strip's icons and keycaps.

use rune::{Color, El, Icon, icon, row, text};
use ui_base::faces::{Avatar, Mood, bot_face, orb};
use ui_base::icons::{dray, hero, lucide};
use ui_base::kit::kbd_on;
use ui_base::{App, Shortcut, keycaps};

/// Solid marks, the way a page's favicon is a filled mark rather than a line drawing.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Chat,
    Diff,
    Folder,
    Terminal,
    Globe,
    NewTask,
    Server,
    /// A session mid-turn.
    Working,
    /// A subagent at work.
    Gyro,
    /// A task's own face, by its id.
    Face(String),
}

/// lucide's folder as the project picker fills it.
static FOLDER_FILLED: Icon = Icon::svg(
    "lucide-folder-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path></svg>"##,
);

impl Mark {
    /// Drawn in `ink`, which only the plain marks take.
    pub fn el(&self, app: &App, ink: Color) -> El {
        let look = app.look();
        let (glyph, size) = match self {
            Mark::Chat => (&hero::CHAT_BUBBLE_OVAL_LEFT, 16.0),
            Mark::Diff => (&hero::DOCUMENT_PLUS, 16.0),
            Mark::Folder => (&FOLDER_FILLED, 14.0),
            Mark::Terminal => (&hero::COMMAND_LINE, 16.0),
            Mark::Globe => (&dray::GLOBE_FILLED, 16.0),
            Mark::NewTask => (&dray::NEW_TASK, 16.0),
            Mark::Server => (&lucide::SERVER, 14.0),
            Mark::Working | Mark::Gyro => return orb(look, 16.0),
            Mark::Face(id) => return bot_face(look, &Avatar::seeded(id), 16.0, Mood::default()),
        };
        icon(glyph, size).color(ink)
    }

    /// As a menu's row leads with it.
    pub fn in_menu(&self, app: &App) -> El {
        let c = &app.look().c;
        self.el(app, c.muted_foreground)
            .group_color(app.look().var("--accent-foreground"))
    }
}

/// Between two keys folded into one cap: `ShortcutKeys.tsx` draws them apart.
const FOLD: char = '\u{2009}';

/// The caps for one or more shortcuts. Several sharing their modifiers fold
/// into one hint (`⌘ Shift [ ]`), and an unbound one adds nothing.
pub fn fold(caps: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let caps: Vec<_> = caps.into_iter().filter(|c| !c.is_empty()).collect();
    let Some(first) = caps.first() else { return caps };
    let mods = &first[..first.len() - 1];
    if caps.len() < 2 || caps.iter().any(|c| &c[..c.len() - 1] != mods) {
        return caps;
    }
    let keys: Vec<&str> = caps.iter().filter_map(|c| c.last()).map(String::as_str).collect();
    let mut one = mods.to_vec();
    one.push(keys.join(&FOLD.to_string()));
    vec![one]
}

/// `ShortcutKeys.tsx`, or `None` where every one of them is unbound. `lit` is
/// its ink while the row it sits in is highlighted.
pub fn shortcut_keys(app: &App, shortcuts: &[Shortcut], lit: Color) -> Option<El> {
    let look = app.look();
    let groups = fold(shortcuts.iter().map(|s| keycaps(app, *s)).collect());
    let mut caps = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            caps.push(text("/").font(ui_base::type_::XS).color(look.c.muted_foreground));
        }
        caps.extend(group.iter().map(|cap| match cap.split_once(FOLD) {
            None => kbd_on(look, cap, lit),
            Some((a, b)) => {
                let key = |k| {
                    text(k)
                        .font(ui_base::type_::medium(ui_base::type_::XS))
                        .color(look.c.muted_foreground)
                        .group_color(lit)
                };
                kbd_on(look, a, lit).gap(4.0).child(key(b))
            }
        }));
    }
    (!caps.is_empty()).then(|| row().items_center().gap(4.0).children(caps))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(all: &[&[&str]]) -> Vec<Vec<String>> {
        all.iter().map(|c| c.iter().map(|k| k.to_string()).collect()).collect()
    }

    #[test]
    fn a_pair_sharing_its_modifiers_is_one_hint() {
        let pair = caps(&[&["Ctrl", "Shift", "["], &["Ctrl", "Shift", "]"]]);
        assert_eq!(fold(pair), caps(&[&["Ctrl", "Shift", "[\u{2009}]"]]));
        let apart = caps(&[&["Ctrl", "["], &["Alt", "]"]]);
        assert_eq!(fold(apart.clone()), apart);
        assert_eq!(fold(caps(&[&[], &["Ctrl", "T"]])), caps(&[&["Ctrl", "T"]]));
    }
}
