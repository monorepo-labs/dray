//! What a bot saved as its face, and the shape and colour it draws as
//! (`lib/botAvatar.ts`).

use dray_core::bots::{Bot, BotAvatar};
use rune::{Color, color::oklch_wide};

use crate::{COLOURS, SHAPES};

/// A body in a 100-unit box, and its eyes: width, height, the space between, and how far down they sit.
#[derive(Debug)]
pub struct Shape {
    pub name: &'static str,
    pub eyes: [f32; 4],
    pub path: &'static str,
}

/// One of the picker's colours. `hue` is what a pick writes for builds from before names.
#[derive(Debug, PartialEq)]
pub struct Colour {
    pub name: &'static str,
    pub label: &'static str,
    pub hue: f32,
    pub fill: u32,
}

/// What a bot saved as its face.
#[derive(Clone, Debug, PartialEq)]
pub struct Avatar {
    pub shape: String,
    pub hue: f32,
    pub colour: Option<String>,
}

/// A new bot's face before anyone picks one.
impl Default for Avatar {
    fn default() -> Avatar {
        Avatar {
            shape: "round".into(),
            hue: 250.0,
            colour: Some("white".into()),
        }
    }
}

impl From<&BotAvatar> for Avatar {
    fn from(saved: &BotAvatar) -> Avatar {
        Avatar {
            shape: saved.shape.clone(),
            hue: saved.hue as f32,
            colour: saved.colour.clone(),
        }
    }
}

impl From<Avatar> for BotAvatar {
    fn from(face: Avatar) -> BotAvatar {
        BotAvatar {
            shape: face.shape,
            hue: face.hue.into(),
            colour: face.colour,
        }
    }
}

/// Shapes no longer drawn, and the one a bot saved with them now takes.
const RETIRED: [(&str, &str); 2] = [("organic", "round"), ("sun", "nub")];

/// Colours a bare hue stands for: the eight a face could be before they had names.
const BY_HUE: [&str; 8] = ["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"];

/// `Math.imul(hash, 31) + charCodeAt(0)` over a string's characters.
pub(crate) fn hash(seed: &str) -> u32 {
    // Past the basic plane, a character's first half alone.
    let unit = |c: char| c.encode_utf16(&mut [0; 2])[0] as u32;
    seed.chars().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(unit(c)))
}

impl Avatar {
    /// A bot's own face, or the one its id makes.
    pub fn of(bot: &Bot) -> Avatar {
        let own = bot.avatar.as_ref().map(Avatar::from);
        own.unwrap_or_else(|| Avatar::seeded(&bot.id))
    }

    /// The face of something with no pick of its own. The same on every client.
    pub fn seeded(seed: &str) -> Avatar {
        // Mixed before use: ids that differ only at the end move the low bits alone.
        let mut hash = hash(seed);
        hash = (hash ^ (hash >> 16)).wrapping_mul(0x45d_9f3b);
        hash ^= hash >> 16;
        let colour = &COLOURS[(hash >> 8) as usize % COLOURS.len()];
        Avatar {
            shape: SHAPES[hash as usize % SHAPES.len()].name.into(),
            hue: colour.hue,
            colour: Some(colour.name.into()),
        }
    }

    /// What picking `colour` writes: its name, and its hue for older builds.
    pub fn with_colour(&self, colour: &Colour) -> Avatar {
        Avatar {
            hue: colour.hue,
            colour: Some(colour.name.into()),
            ..self.clone()
        }
    }

    /// The shape this is drawn as: its own, its heir's if retired, or round for a name
    /// this build cannot draw.
    pub fn shape(&self) -> &'static Shape {
        let heir = RETIRED.iter().find(|(old, _)| *old == self.shape);
        let name = heir.map_or(self.shape.as_str(), |(_, heir)| heir);
        SHAPES.iter().find(|s| s.name == name).unwrap_or(&SHAPES[0])
    }

    /// Its colour's name where it has one, else the one its hue was picked as, else none.
    pub fn colour(&self) -> Option<&'static Colour> {
        let named = self.colour.as_deref();
        COLOURS
            .iter()
            .find(|c| Some(c.name) == named)
            .or_else(|| COLOURS.iter().find(|c| BY_HUE.contains(&c.name) && c.hue == self.hue))
    }

    /// The body's flat fill: the palette's own, or near its lightness for a bare hue.
    /// That one can lie outside the screen's colours, as the CSS it is mixed from does.
    pub fn fill(&self) -> Color {
        self.colour()
            .map_or_else(|| oklch_wide(0.68, 0.15, self.hue), |c| Color::srgb(c.fill))
    }
}

#[cfg(test)]
#[path = "avatar_tests.rs"]
mod tests;
