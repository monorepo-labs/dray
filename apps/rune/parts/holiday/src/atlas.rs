//! What the renders say of the scene (`atlas.json`): where each part stands, in
//! points of a scene 2600 wide, y up from the page's foot. The React app's own
//! files, read where they are, so a new render needs no port.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const JSON: &str = include_str!("../../../../desktop/src/components/holiday/atlas.json");

#[derive(Deserialize)]
pub struct Atlas {
    pub yaw: Vec<f64>,
    pub pitch: Vec<f64>,
    pub px: f64,
    pub crest: Vec<f64>,
    /// x, y, which colour and whose tree.
    pub lamps: Vec<(f64, f64, usize, usize)>,
    pub pines: Vec<PinePlace>,
    men: Men,
    parts: HashMap<String, Cut>,
}

#[derive(Deserialize)]
pub struct PinePlace {
    pub i: usize,
    pub y: f64,
    pub tall: f64,
    pub foot: [f64; 2],
}

#[derive(Deserialize)]
struct Men {
    big: ManPlace,
    small: ManPlace,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManPlace {
    pub foot: [f64; 2],
    pub y: f64,
    pub head: [f64; 2],
    pub r: [f64; 3],
    pub turn: f64,
    pub shoulder_l: [f64; 2],
    pub shoulder_r: [f64; 2],
    pub eyes: [[f64; 3]; 2],
}

/// A part's box in the sheet's own px, and its bottom left in the scene.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "[f64; 6]")]
pub struct Cut {
    pub u: f64,
    pub v: f64,
    pub w: f64,
    pub h: f64,
    pub x: f64,
    pub y: f64,
}

impl From<[f64; 6]> for Cut {
    fn from([u, v, w, h, x, y]: [f64; 6]) -> Cut {
        Cut { u, v, w, h, x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Big,
    Small,
}

impl Who {
    pub const fn name(self) -> &'static str {
        match self {
            Who::Big => "big",
            Who::Small => "small",
        }
    }
}

impl Atlas {
    pub fn get() -> &'static Atlas {
        static ATLAS: OnceLock<Atlas> = OnceLock::new();
        ATLAS.get_or_init(|| serde_json::from_str(JSON).expect("atlas.json is ours"))
    }

    pub fn cut(&self, part: &str) -> Cut {
        self.parts[part]
    }

    pub fn man(&self, who: Who) -> &ManPlace {
        match who {
            Who::Big => &self.men.big,
            Who::Small => &self.men.small,
        }
    }
}
