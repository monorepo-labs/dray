//! The rows, cards and confirms every Settings tab is made of, the tab list, the org badge, copy prompts.
//!
//! One place, so a page cannot drift a pixel from the next. A widget takes the
//! [`Look`] and answers an [`El`](rune::El); the caller chains its own handlers.
//! The two that remember something between frames, [`command_chip`] and
//! [`RowReorder`], take the [`App`](ui_base::App) and keep it there themselves.

mod card;
mod command;
mod confirm;
mod heading;
mod instead;
mod org;
pub mod prompts;
mod reorder;
mod setting;
mod slide;
mod tabs;
mod tile;
mod toggle;

pub use card::{CardRow, LinkRow, Section, card, divided, note, notes};
pub use command::command_chip;
pub use confirm::{CancelOrConfirm, ConfirmOrKeep};
pub use heading::{Heading, header_action, header_lead, own_title, with_heading};
pub use instead::{empty_row, signed_out, unread};
pub use org::org_badge;
pub use reorder::{Moved, RowReorder, Writing};
pub use setting::SettingRow;
pub use tabs::{ALL_SETTINGS_TABS, HAS_ISLAND, SETTINGS_TABS, is_settings_tab};
pub use tile::{IconTile, Mark, Status};
pub use toggle::{IconToggle, ToggleChip};

use rune::{Color, El, text};
use ui_base::kit::Look;
use ui_base::type_;

/// Words in a component's own type, or an element the caller has styled itself, colour included.
pub enum Words {
    Text(String),
    El(El),
}

impl From<&str> for Words {
    fn from(s: &str) -> Words {
        Words::Text(s.into())
    }
}

impl From<String> for Words {
    fn from(s: String) -> Words {
        Words::Text(s)
    }
}

impl From<El> for Words {
    fn from(e: El) -> Words {
        Words::El(e)
    }
}

impl Words {
    /// A row's name: one line, cut short where the row runs out.
    fn title(self, ink: Color) -> El {
        self.styled(|s| text(s).font(type_::medium(type_::UI)).color(ink).truncate())
    }

    /// The line under it, which wraps.
    fn detail(self, look: &Look) -> El {
        self.styled(|s| text(s).font(type_::XS).color(look.c.muted_foreground).wrap())
    }

    fn styled(self, style: impl FnOnce(String) -> El) -> El {
        match self {
            Words::Text(s) => style(s),
            Words::El(e) => e,
        }
    }
}
