//! The living scene (`HolidayAlive.tsx`): it plays as the page opens, rests, and
//! answers the cursor from then on. Nothing wants a click.

use rune::Pixels;

use crate::art::{Sheet, atlas};
use crate::fade::{EASE_OUT, Fade};
use crate::ice;
use crate::page::Surroundings;
use crate::rime::{CORNER, Frost};
use crate::rng::Rng;
use crate::runner::{Act, Job};
use crate::stage::{Page, Stage, undone};
use crate::world::{Point, World};

/// The longest the world is run at once, in seconds: past it, its springs shake.
const STRIDE: f64 = 0.05;
/// Where the cursor melts the frost, in points from the corner.
const WARM: [f64; 2] = [150.0, 110.0];

pub enum Say {
    Around(Surroundings),
    /// The cursor on the window, or none once it is off the page.
    Cursor(Option<[f32; 2]>),
    /// The sheet for a mode, or none where it would not open.
    Sheet(bool, Option<&'static Sheet>),
    /// The frost's tile, as bytes for its texture.
    Ice(Vec<u8>),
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
    /// From the page's bottom left.
    cursor: Option<Point>,
    jobs: Vec<Job<Say>>,
    /// The mode last asked for a picture of.
    asked: Option<bool>,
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
            jobs: vec![Box::new(|| Say::Ice(ice_bytes()))],
            asked: None,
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
        if self.asked != Some(around.night) {
            let night = around.night;
            self.asked = Some(night);
            self.jobs.push(Box::new(move || Say::Sheet(night, atlas(night))));
        }
        self.fades();
        self.freeze();
        if let Some((w, h)) = around.size()
            && self.size != Some((w, h))
        {
            self.size = Some((w, h));
            self.world.resize(w, h);
            self.marked = true;
        }
    }

    /// The picture for the mode on screen. The last one stays up until it comes.
    fn picture(&mut self, night: bool, sheet: Option<&Sheet>) {
        let Some(sheet) = sheet.filter(|_| night == self.around.night) else {
            return;
        };
        let (w, h) = sheet.size;
        self.stage.sheet.set_shared(w as u32, h as u32, sheet.rgba.clone());
        self.world.night = night;
        self.shown = Some((night, sheet.of));
        self.fades();
    }

    fn fades(&mut self) {
        let up = self.around.on && self.shown.is_some();
        self.fade.aim(if up { 1.0 } else { 0.0 });
    }

    fn freeze(&mut self) {
        let keep = self.around.keep();
        if let Some(frost) = &mut self.frost {
            frost.thaw(!self.around.on);
            if self.around.size().is_some() {
                frost.keep_clear(keep);
            }
        }
    }

    /// Where the cursor is on the page. Taken as it moves: the page moving under a
    /// cursor at rest is not the cursor brushing by.
    fn on_page(&self, [x, y]: [f32; 2]) -> Option<Point> {
        let [left, top, _, h] = self.around.page?;
        Some(Point {
            x: f64::from(x - left),
            y: f64::from(h - (y - top)),
        })
    }
}

fn ice_bytes() -> Vec<u8> {
    let table: Vec<u8> = (0..=1023)
        .map(|v| (undone(f64::from(v) / 1023.0) * 255.0).round() as u8)
        .collect();
    let byte = |v: f32| table[(v * 1023.0).round() as usize];
    ice::tile()
        .iter()
        .flat_map(|[b, born]| [byte(*b), byte(*born), 0, 255])
        .collect()
}

impl Act for Show {
    type Say = Say;

    fn job(&mut self) -> Option<Job<Say>> {
        self.jobs.pop()
    }

    fn hear(&mut self, say: Say) {
        match say {
            Say::Around(around) => self.around(around),
            Say::Cursor(at) => self.cursor = at.and_then(|at| self.on_page(at)),
            Say::Sheet(night, sheet) => self.picture(night, sheet),
            Say::Ice(bytes) => {
                self.stage.ice.set(ice::WIDE as u32, ice::HIGH as u32, bytes);
                self.frost = Some(Frost::new(0.0));
                self.freeze();
            }
        }
    }

    fn fps(&self) -> f64 {
        60.0
    }

    fn step(&mut self, dt: f64) -> bool {
        if self.size.is_none() {
            return false;
        }
        let at = self.cursor;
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
            night: self.world.night,
            frosts_at_night: self.around.night,
            words: self.around.words_up(),
            sheet: self.shown.map(|s| s.1),
        };
        self.stage.draw(&self.world, frost, &page);
    }
}
