use rune::{Color, El, Icon, icon, row};
use ui_base::kit::Look;
use ui_base::{fade, radius};

/// A glyph drawn at the size and in the colour its place gives it, or an
/// element that has its own of both: Rune hands no colour down to a child.
pub enum Mark {
    Icon(&'static Icon),
    El(El),
}

impl From<&'static Icon> for Mark {
    fn from(i: &'static Icon) -> Mark {
        Mark::Icon(i)
    }
}

impl From<El> for Mark {
    fn from(e: El) -> Mark {
        Mark::El(e)
    }
}

impl Mark {
    pub(crate) fn draw(self, size: f32, ink: Color) -> El {
        match self {
            Mark::Icon(i) => icon(i, size).color(ink),
            Mark::El(e) => e,
        }
    }
}

/// A connection, as a tile's dot says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Connected,
    Connecting,
    Disconnected,
}

/// A row's icon on its tile, with a connection's dot on its corner where it has one.
pub struct IconTile {
    mark: Mark,
    status: Option<Status>,
    dim: bool,
}

impl IconTile {
    pub fn new(mark: impl Into<Mark>) -> IconTile {
        IconTile {
            mark: mark.into(),
            status: None,
            dim: false,
        }
    }

    pub fn status(mut self, status: impl Into<Option<Status>>) -> Self {
        self.status = status.into();
        self
    }

    /// Off, or not there.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    pub fn build(self, look: &Look) -> El {
        let c = &look.c;
        let dot = self.status.map(|status| {
            let ink = match status {
                Status::Connected => c.accent_add,
                Status::Connecting => c.accent_command,
                Status::Disconnected => c.destructive,
            };
            // `ring-card`, even in light, where the card under it has a grey of its own.
            rune::el()
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(ink)
                .outline(2.0, 0.0, c.card)
                .pin(None, None, Some(-2.0), Some(-2.0))
        });
        let ink = if self.dim {
            fade(c.muted_foreground, 0.6)
        } else {
            c.foreground
        };
        row()
            .size(32.0, 32.0)
            .center()
            .radius(radius::LG)
            .fill(c.veil_raised)
            .child(self.mark.draw(16.0, ink))
            .children(dot)
    }
}
