//! The living scene (`HolidayAlive.tsx`): it plays as the page opens, rests, and
//! answers the cursor from then on. Nothing wants a click.

use rune::Pixels;

use crate::art::{Art, load};
use crate::fade::{EASE_OUT, Fade};
use crate::ice;
use crate::page::Surroundings;
use crate::rime::{CORNER, Frost};
use crate::rng::Rng;
use crate::runner::Act;
use crate::stage::{Page, Stage, sheet, undone};
use crate::world::{Point, World};

/// The longest the world is run at once, in seconds: past it, its springs shake.
const STRIDE: f64 = 0.05;
/// Where the cursor melts the frost, in points from the corner.
const WARM: [f64; 2] = [150.0, 110.0];

pub enum Say {
    Around(Surroundings),
    /// The cursor on the window, or none once it is off the page.
    Cursor(Option<[f32; 2]>),
}

/// The scene's textures, which the page draws and the show fills.
#[derive(Clone)]
pub struct Textures {
    pub sheet: Pixels,
    pub frame: Pixels,
    pub marks: Pixels,
    pub ice: Pixels,
}

pub struct Show {
    stage: Stage,
    world: World,
    frost: Option<Frost>,
    around: Surroundings,
    cursor: Option<[f32; 2]>,
    /// The mode the picture on stage is for, and its size.
    shown: Option<(bool, (usize, usize))>,
    fade: Fade,
    size: Option<(f64, f64)>,
    /// Whether the marks still say something the last frame put there.
    marked: bool,
}

impl Show {
    pub fn new(rng: Rng) -> Show {
        Show {
            stage: Stage::new(),
            world: World::new(rng),
            frost: None,
            around: Surroundings::default(),
            cursor: None,
            shown: None,
            fade: Fade::new(0.9, EASE_OUT),
            size: None,
            marked: true,
        }
    }

    pub fn textures(&self) -> Textures {
        let Stage {
            sheet,
            frame,
            marks,
            ice,
            ..
        } = &self.stage;
        Textures {
            sheet: sheet.clone(),
            frame: frame.clone(),
            marks: marks.clone(),
            ice: ice.clone(),
        }
    }

    /// Whether it has a page to play on.
    pub fn ready(&self) -> bool {
        self.size.is_some()
    }

    fn around(&mut self, around: Surroundings) {
        self.around = around;
        if self.shown.is_none_or(|(night, _)| night != around.night) {
            self.picture();
        }
        if self.frost.is_none() {
            self.freeze();
        }
        let up = around.on && self.shown.is_some();
        self.fade.aim(if up { 1.0 } else { 0.0 });
        let keep = around.keep();
        if let Some(frost) = &mut self.frost {
            frost.thaw(!around.on);
            if around.size().is_some() {
                frost.keep_clear(keep);
            }
        }
        if let Some((w, h)) = around.size()
            && self.size != Some((w, h))
        {
            self.size = Some((w, h));
            self.world.resize(w, h);
            self.marked = true;
        }
    }

    /// The picture for the mode on screen. The last one stays up where there is none.
    fn picture(&mut self) {
        let night = self.around.night;
        let Some(got) = load(Art::Atlas, night) else { return };
        let all = sheet(&got);
        self.stage.sheet.set(all.w as u32, all.h as u32, all.rgba);
        self.world.night = night;
        self.shown = Some((night, (got.w, got.h)));
    }

    fn freeze(&mut self) {
        let table: Vec<u8> = (0..=1023)
            .map(|v| (undone(f64::from(v) / 1023.0) * 255.0).round() as u8)
            .collect();
        let byte = |v: f32| table[(v * 1023.0).round() as usize];
        let ice = ice::tile()
            .iter()
            .flat_map(|[b, born]| [byte(*b), byte(*born), 0, 255])
            .collect();
        self.stage.ice.set(ice::WIDE as u32, ice::HIGH as u32, ice);
        self.frost = Some(Frost::new(0.0));
    }

    /// The cursor on the page, from its bottom left.
    fn cursor(&self) -> Option<Point> {
        let [left, top, _, h] = self.around.page?;
        let [x, y] = self.cursor?;
        Some(Point {
            x: f64::from(x - left),
            y: f64::from(h - (y - top)),
        })
    }
}

impl Act for Show {
    type Say = Say;

    fn hear(&mut self, say: Say) {
        match say {
            Say::Around(around) => self.around(around),
            Say::Cursor(at) => self.cursor = at,
        }
    }

    fn fps(&self) -> f64 {
        60.0
    }

    fn step(&mut self, dt: f64) -> bool {
        if self.size.is_none() {
            return false;
        }
        let at = self.cursor();
        let mut busy = false;
        if self.shown.is_some() {
            self.world.point(at);
            let strides = (dt / STRIDE).ceil();
            for _ in 0..strides as usize {
                self.world.step(dt / strides);
            }
            busy = self.world.awake;
        }
        if let Some(frost) = &mut self.frost {
            let near = at.filter(|at| at.x < WARM[0] && at.y < WARM[1]);
            frost.point(near.map(|at| Point {
                x: at.x,
                y: CORNER[1] - at.y,
            }));
            frost.step(dt);
            busy |= frost.busy();
        }
        self.fade.step(dt);
        busy || self.fade.busy()
    }

    fn draw(&mut self) {
        if self.size.is_none() {
            return;
        }
        let frost = self.frost.as_ref();
        let marks = self.world.trodden() || frost.is_some_and(Frost::warm);
        if marks || self.marked {
            self.stage.mark(&self.world, frost);
        }
        self.marked = marks;
        let page = Page {
            scale: f64::from(self.around.scale),
            fade: self.fade.at(),
            night: self.around.night,
            words: self.around.words_up(),
            sheet: self.shown.map(|s| s.1),
        };
        self.stage.draw(&self.world, frost, &page);
    }
}
