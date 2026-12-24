//! The strip's icons and keycaps.

use rune::{Color, El, icon};
use ui_base::faces::{Orb, OrbState, session_avatar};
use ui_base::icons::{dray, hero, lucide};
use ui_base::kit::shortcut_keys_lit;
use ui_base::{App, Shortcut, hint};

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

impl Mark {
    /// Drawn in `ink`, which only the plain marks take.
    pub fn el(&self, app: &App, ink: Color) -> El {
        let look = app.look();
        let (glyph, size) = match self {
            Mark::Chat => (&hero::CHAT_BUBBLE_OVAL_LEFT, 16.0),
            Mark::Diff => (&hero::DOCUMENT_PLUS, 16.0),
            Mark::Folder => (&lucide::FOLDER_FILLED, 14.0),
            Mark::Terminal => (&hero::COMMAND_LINE, 16.0),
            Mark::Globe => (&dray::GLOBE_FILLED, 16.0),
            Mark::NewTask => (&dray::NEW_TASK, 16.0),
            Mark::Server => (&lucide::SERVER, 14.0),
            Mark::Working | Mark::Gyro => {
                let state = if *self == Mark::Gyro {
                    OrbState::Gyro
                } else {
                    OrbState::Working
                };
                return Orb::new(state).size(16.0).label("Working").el(look);
            }
            Mark::Face(id) => return session_avatar(look, id),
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

/// The hint for these, or `None` where every one of them is unbound. `lit` is
/// its ink while the row it sits in is highlighted.
pub fn shortcut_keys(app: &App, shortcuts: &[Shortcut], lit: Color) -> Option<El> {
    shortcut_keys_lit(app.look(), &hint(app, shortcuts), lit)
}
