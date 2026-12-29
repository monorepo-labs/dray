//! Holiday mode: the Christmas scene behind the new-task page, the snow on its
//! wordmark, and the snowflake at its foot (`Holiday.tsx`, `holiday/*`).
//!
//! ```text
//! world.rs   everything that moves       rime.rs  the frost in the corner
//! stage.rs   the two written down for    scene.wgsl, which draws them
//! still.rs   one picture instead, where the machine would pay too much
//! logo.rs    the snow on the wordmark    runner.rs, clock.rs  when any of it runs
//! ```

mod art;
mod atlas;
mod clock;
mod fade;
mod fit;
mod ice;
mod logo;
mod page;
mod raster;
mod rime;
mod rng;
mod runner;
mod show;
mod stage;
mod still;
mod world;

use std::time::Duration;

use rune::{Anim, Curve, Easing, El, ElementShader, Pixels, ShaderSpec, Tx, col, el, row};
use ui_base::{Action, App, Landmark, Page, Part, Place, holiday, icons::lucide};
use ui_kit::{Button, Size, Variant};
use ui_theme::fade as thinned;

use crate::logo::{PAD, SNOW_H, SNOW_W, Snow};
use crate::page::{Bounds, Surroundings};
use crate::rime::CORNER;
use crate::rng::Rng;
use crate::runner::{Pose, Runner};
use crate::show::{Say, Show, Textures};
use crate::still::Still;

pub struct Holiday;

/// How long the scene stays after it is turned off, to fade and thaw.
const LEAVING: Duration = Duration::from_secs(1);
/// The snowflake's own room at the foot of the page.
const FOOT: f32 = 44.0;

/// The moment a snapshot shows, since nothing moves by itself in one: how many
/// seconds in, and where the cursor is on the window at each.
#[derive(Clone, Copy)]
pub struct Moment {
    pub seconds: f64,
    pub cursor: fn(f64) -> Option<[f32; 2]>,
}

/// Puts a snapshot at `moment`.
pub fn pose(app: &mut App, moment: Moment) {
    app.part_mut::<State>().moment = Some(moment);
}

#[derive(Default)]
struct State {
    around: Surroundings,
    scene: Slot<Scene>,
    logo: Slot<Logo>,
    /// The window is hidden, minimised, or covered whole.
    hidden: bool,
    /// The page leaves the snowflake too little room.
    no_foot: bool,
    /// Moves each time it is turned on or off, so a late leaving is told apart.
    turn: u64,
    moment: Option<Moment>,
}

/// A part of the page: mounted while on or on its way out.
struct Slot<T> {
    mounted: bool,
    /// Its page is on screen.
    seen: bool,
    /// Once it was off on this page, so coming back is a change to show.
    by_hand: bool,
    here: Option<T>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot {
            mounted: false,
            seen: false,
            by_hand: false,
            here: None,
        }
    }
}

impl<T> Slot<T> {
    fn mount(&mut self, on: bool) {
        self.mounted = true;
        self.by_hand = !on;
        self.here = None;
    }
}

enum Scene {
    Living {
        run: Runner<Show>,
        on: Textures,
    },
    Still {
        run: Runner<Still>,
        page: Pixels,
        ice: Pixels,
    },
}

impl Scene {
    fn tell(&self, around: Surroundings) {
        match self {
            Scene::Living { run, .. } => run.say(Say::Around(around)),
            Scene::Still { run, .. } => run.say(around),
        }
    }

    fn see(&self, seen: bool) {
        match self {
            Scene::Living { run, .. } => run.see(seen),
            Scene::Still { run, .. } => run.see(seen),
        }
    }

    fn hide(&self, hidden: bool) {
        match self {
            Scene::Living { run, .. } => run.hide(hidden),
            Scene::Still { run, .. } => run.hide(hidden),
        }
    }
}

struct Logo {
    run: Runner<Snow>,
    drawn: Pixels,
    look: logo::Look,
    /// There is snow to show.
    up: bool,
}

/// What a page's look at the app comes to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Now {
    on: bool,
    night: bool,
    /// `None` while the machine has not answered: nothing is drawn yet.
    still: Option<bool>,
    scale: f32,
}

impl Now {
    fn of(app: &App) -> Now {
        let scale = app.window.get().scale;
        Now {
            on: holiday::mode(app),
            night: app.look().dark,
            still: still(app),
            scale: if scale > 0.0 { scale } else { 1.0 },
        }
    }
}

/// Whether the scene holds still: the reader asked for less motion, or the
/// machine would pay too much for it. A dev build can say, with `DRAY_HOLIDAY=moves`
/// or `still`, or `dray.holidayMoves`.
fn still(app: &App) -> Option<bool> {
    let facts = app.window.get();
    let forced = match holiday::asked() {
        Some("moves") => Some(false),
        Some("still") => Some(true),
        _ if cfg!(debug_assertions) => app.prefs.bool("dray.holidayMoves").map(|moves| !moves),
        _ => None,
    };
    facts.reduced_motion.then_some(true).or(forced).or(facts.software)
}

impl Part for Holiday {
    fn id(&self) -> &'static str {
        "holiday"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Backdrop(Page::NewTask) if holiday::days(app) => Some(backdrop(app)),
            Place::Backdrop(Page::NewTask) => Some(looks_as_it_opens()),
            Place::OnWordmark if holiday::days(app) => Some(wordmark(app)),
            Place::Foot(Page::NewTask) if holiday::days(app) => Some(foot(app)),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match *action {
            Action::Lies(mark, at) => moved(app, |around| match mark {
                Landmark::Composer => around.form = at,
                Landmark::ComposerList => around.list = at,
            }),
            Action::PagePointer(at) => {
                let state = app.part_mut::<State>();
                if let Some(Scene::Living { run, .. }) = &state.scene.here {
                    run.say(Say::Cursor(at));
                }
            }
            Action::WindowShown(shown) => {
                let state = app.part_mut::<State>();
                state.hidden = !shown;
                if let Some(scene) = &state.scene.here {
                    scene.hide(!shown);
                }
                if let Some(logo) = &state.logo.here {
                    logo.run.hide(!shown);
                }
                // The rest of the app may want to know it too.
                return false;
            }
            _ => return false,
        }
        true
    }
}

/// Says how high the snow stands on the page, and answers whether that changed.
fn lay_horizon(app: &mut App) -> bool {
    let state = app.part_mut::<State>();
    let there = state.around.on && state.scene.here.is_some();
    let size = state.around.size().filter(|_| there);
    holiday::set_horizon(app, size.map_or([0.0; 2], |(w, _)| fit::horizon(w).map(|up| up as f32)))
}

/// Something on the page lies elsewhere now.
fn moved(app: &mut App, change: impl FnOnce(&mut Surroundings)) {
    let state = app.part_mut::<State>();
    let was = state.around;
    change(&mut state.around);
    if state.around != was
        && let Some(scene) = &state.scene.here
    {
        scene.tell(state.around);
    }
}

/// Brings what is on the page in line with how the app stands.
fn sync(app: &mut App) {
    let now = Now::of(app);
    let handle = app.handle();
    let state = app.part_mut::<State>();
    let turned = state.around.on != now.on;
    state.around = Surroundings {
        on: now.on,
        night: now.night,
        scale: now.scale,
        ..state.around
    };
    let (hidden, moment) = (state.hidden, state.moment);

    let slot = &mut state.scene;
    let stale = slot
        .here
        .as_ref()
        .is_some_and(|s| Some(matches!(s, Scene::Still { .. })) != now.still);
    if stale {
        slot.here = None;
    }
    if let Some(still) = now.still
        && slot.mounted
        && slot.here.is_none()
        && (now.on || stale)
    {
        let scene = open_scene(still, handle.is_some(), moment);
        scene.hide(hidden);
        scene.see(slot.seen);
        slot.here = Some(scene);
    }
    if let Some(scene) = &slot.here {
        scene.tell(state.around);
    }

    let slot = &mut state.logo;
    if now.still.is_some() && slot.mounted && slot.here.is_none() && now.on {
        let mut snow = Snow::new();
        let drawn = snow.drawn.clone();
        let up = handle.is_none() || (!slot.by_hand && logo::settled());
        if let Some(handle) = handle.clone().filter(|_| !up) {
            snow.once_drawn(move || {
                handle.update(|app: &mut App, _| {
                    if let Some(logo) = &mut app.part_mut::<State>().logo.here {
                        logo.up = true;
                    }
                });
            });
        }
        let run = match (&handle, moment) {
            (None, moment) => {
                let seconds = moment.map_or(0.0, |m| m.seconds);
                Runner::held(
                    snow,
                    Pose {
                        ready: |_| true,
                        seconds,
                        said: Box::new(|_| None),
                    },
                )
            }
            _ => Runner::live(snow),
        };
        run.hide(hidden);
        run.see(slot.seen);
        slot.here = Some(Logo {
            run,
            drawn,
            look: logo::Look::default(),
            up,
        });
    }
    if let Some(logo) = &mut slot.here {
        let look = logo::Look {
            night: now.night,
            still: now.still == Some(true),
            scale: now.scale,
        };
        if logo.look != look {
            logo.look = look;
            logo.run.say(look);
        }
    }

    if turned {
        state.turn += 1;
        if let (false, Some(handle)) = (now.on, handle) {
            let turn = state.turn;
            std::thread::spawn(move || {
                std::thread::sleep(LEAVING);
                handle.update(move |app: &mut App, _| left(app, turn));
            });
        }
    }
    lay_horizon(app);
}

/// It has faded and thawed since it was turned off.
fn left(app: &mut App, turn: u64) {
    let state = app.part_mut::<State>();
    if state.turn != turn {
        return;
    }
    state.scene.here = None;
    state.logo.here = None;
    state.scene.by_hand = true;
    state.logo.by_hand = true;
}

fn open_scene(still: bool, live: bool, moment: Option<Moment>) -> Scene {
    let Moment { seconds, cursor } = moment.unwrap_or(Moment {
        seconds: 0.0,
        cursor: |_| None,
    });
    if still {
        let scene = Still::new();
        let (page, ice) = (scene.page.clone(), scene.ice.clone());
        let run = if live {
            Runner::live(scene)
        } else {
            Runner::held(
                scene,
                Pose {
                    ready: Still::ready,
                    seconds: 0.0,
                    said: Box::new(|_| None),
                },
            )
        };
        return Scene::Still { run, page, ice };
    }
    let show = Show::new(if live { Rng::by_time() } else { Rng::new(7) });
    let on = show.textures();
    let run = if live {
        Runner::live(show)
    } else {
        let said = Box::new(move |t| Some(Say::Cursor(cursor(t))));
        Runner::held(
            show,
            Pose {
                ready: Show::ready,
                seconds,
                said,
            },
        )
    };
    Scene::Living { run, on }
}

/// Nothing seen, which calls [`sync`] whenever how the app stands has changed.
fn watch(app: &App) -> El {
    let Now {
        on,
        night,
        still,
        scale,
    } = Now::of(app);
    el().key(format!("holiday/{on}/{night}/{still:?}/{scale}"))
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .on_mount(|app: &mut App, _| sync(app))
}

/// Nothing, on a day that was none when last looked at: the page opening looks again.
fn looks_as_it_opens() -> El {
    el().key("holiday/days")
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .on_mount(|app: &mut App, _| holiday::check(app))
}

/// The Christmas scene behind the new task page.
fn backdrop(app: &App) -> El {
    let state = app.part::<State>();
    let mut root = el()
        .key("holiday/scene")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .inert()
        .a11y_hidden()
        .instant_changes()
        .on_mount(|app: &mut App, _| {
            holiday::check(app);
            let on = holiday::mode(app);
            app.part_mut::<State>().scene.mount(on);
            sync(app);
        })
        .on_unmount(|app: &mut App, _| {
            let state = app.part_mut::<State>();
            state.scene = Slot::default();
            state.around.page = None;
            lay_horizon(app);
        })
        .on_visible(|app: &mut App, seen, _| {
            let slot = &mut app.part_mut::<State>().scene;
            slot.seen = seen;
            if let Some(scene) = &slot.here {
                scene.see(seen);
            }
        })
        .on_layout_tx(|app: &mut App, at: Bounds, tx| {
            moved(app, |around| around.page = Some(at));
            if !lay_horizon(app) {
                tx.live_only();
            }
        })
        .child(watch(app));
    match state.and_then(|s| s.scene.here.as_ref()) {
        Some(Scene::Living { on, .. }) => {
            let shader = ElementShader::new(ShaderSpec::new(stage::SHADER))
                .texture(&on.sheet)
                .texture(&on.frame)
                .texture(&on.marks)
                .texture(&on.ice)
                .hide_while_compiling();
            root = root.child(el().key("living").absolute(0.0, 0.0).w_full().h_full().shader(shader));
        }
        Some(Scene::Still { page, ice, .. }) if holiday::mode(app) => {
            let [w, h] = CORNER.map(|v| v as f32);
            root = root
                .child(el().key("still").absolute(0.0, 0.0).w_full().h_full().pixels(page))
                .child(
                    el().key("ice")
                        .pin(Some(0.0), None, None, Some(0.0))
                        .size(w, h)
                        .pixels(ice),
                );
        }
        _ => {}
    }
    root
}

/// The snow on the page's wordmark, inside its box.
fn wordmark(app: &App) -> El {
    let root = el()
        .key("holiday/logo")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .on_mount(|app: &mut App, _| {
            let on = holiday::mode(app);
            app.part_mut::<State>().logo.mount(on);
            sync(app);
        })
        .on_visible(|app: &mut App, seen, _| {
            let slot = &mut app.part_mut::<State>().logo;
            slot.seen = seen;
            if let Some(logo) = &slot.here {
                logo.run.see(seen);
            }
        })
        .on_unmount(|app: &mut App, _| app.part_mut::<State>().logo = Slot::default());
    let Some(logo) = app.part::<State>().and_then(|s| s.logo.here.as_ref()) else {
        return root;
    };
    let change = if still(app) == Some(true) {
        Anim::INSTANT
    } else {
        Curve::tween(0.7, Easing::EASE).into()
    };
    root.child(
        el().key("snow")
            .absolute(-PAD as f32, -PAD as f32)
            .size(SNOW_W as f32, SNOW_H as f32)
            .instant_entrances()
            .opacity(if holiday::mode(app) && logo.up { 1.0 } else { 0.0 })
            .animated_changes()
            .opacity_motion(change)
            .pixels(&logo.drawn),
    )
}

/// The snowflake at the foot of the page, on the composer's own column. It has
/// only the room the composer leaves: a draft that needs it all takes it, rather
/// than running under the button or scrolling the page sooner.
fn foot(app: &App) -> El {
    let hidden = app.part::<State>().is_some_and(|s| s.no_foot);
    let column = row().w_full().max_w(ui_theme::shell::COLUMN).child(toggle(app));
    col()
        .key("holiday/foot")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .justify_end()
        .on_layout_tx(|app: &mut App, [_, _, _, h]: Bounds, tx| {
            let state = app.part_mut::<State>();
            let hidden = h < FOOT;
            if state.no_foot == hidden {
                return tx.live_only();
            }
            state.no_foot = hidden;
            if hidden {
                moved(app, |around| around.button = None);
            }
        })
        .on_unmount(|app: &mut App, _| moved(app, |around| around.button = None))
        .children((!hidden).then(|| col().w_full().h(FOOT).px(16.0).pt(6.0).items_center().child(column)))
}

/// The snowflake that turns holiday mode off and on. The flake, not its box,
/// lines up with the logo, so the box starts its own margin to the left.
///
/// Bare until hovered. The night snow is mid grey, so the flake is white there
/// with a little dark under it.
fn toggle(app: &App) -> El {
    let look = app.look();
    let on = holiday::mode(app);
    let say = if on {
        "Turn off holiday mode"
    } else {
        "Turn on holiday mode"
    };
    let mut flake = rune::icon(&lucide::SNOWFLAKE, 16.0).color(look.c.foreground);
    if look.dark {
        flake = flake.drop_shadow(0.0, 0.0, 4.0, thinned(rune::Color::BLACK, 0.55));
    }
    Button::new("holiday/toggle")
        .name(say)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .trailing(flake)
        .build(look)
        .ml(-7.0)
        .hover_fill(thinned(look.c.background, 0.8))
        .help(say)
        .help_side(rune::Side::Right)
        .on_layout_tx(|app: &mut App, at: Bounds, tx| {
            tx.live_only();
            moved(app, |around| around.button = Some(at));
        })
        .on_press(move |app: &mut App| holiday::set_mode(app, !on))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(on: bool) -> App {
        let mut app = App::bare();
        holiday::set_mode(&mut app, on);
        app.prefs.set("dray.holidayMoves", true);
        app
    }

    fn mount(app: &mut App) {
        let on = holiday::mode(app);
        let state = app.part_mut::<State>();
        state.scene.mount(on);
        state.logo.mount(on);
        sync(app);
    }

    fn here(app: &mut App) -> (bool, bool, bool) {
        let state = app.part_mut::<State>();
        (
            state.scene.here.is_some(),
            state.logo.here.is_some(),
            state.scene.by_hand,
        )
    }

    #[test]
    fn nothing_is_there_until_it_is_on() {
        let mut app = app(false);
        mount(&mut app);
        assert_eq!(here(&mut app), (false, false, true));
        holiday::set_mode(&mut app, true);
        sync(&mut app);
        assert_eq!(here(&mut app), (true, true, true));
    }

    #[test]
    fn turned_off_it_stays_to_leave_and_only_the_last_turn_ends_it() {
        let mut app = app(true);
        mount(&mut app);
        assert_eq!(here(&mut app), (true, true, false));
        holiday::set_mode(&mut app, false);
        sync(&mut app);
        let first = app.part_mut::<State>().turn;
        assert_eq!(here(&mut app), (true, true, false));

        holiday::set_mode(&mut app, true);
        sync(&mut app);
        left(&mut app, first);
        assert_eq!(here(&mut app), (true, true, false));

        holiday::set_mode(&mut app, false);
        sync(&mut app);
        let last = app.part_mut::<State>().turn;
        left(&mut app, last);
        assert_eq!(here(&mut app), (false, false, true));
    }

    #[test]
    fn the_horizon_is_there_with_the_scene_alone_and_goes_by_its_scale() {
        let mut app = app(true);
        let lay = |app: &mut App, w: f32| {
            moved(app, |around| around.page = Some([0.0, 0.0, w, 700.0]));
            lay_horizon(app);
            holiday::horizon(app)
        };
        assert_eq!(lay(&mut app, 960.0), [0.0; 2]);
        mount(&mut app);
        let [foot, clear] = holiday::horizon(&app);
        assert!((70.0..90.0).contains(&foot) && foot < clear, "{foot} {clear}");
        assert!(lay(&mut app, 600.0)[0] < foot);
        holiday::set_mode(&mut app, false);
        sync(&mut app);
        assert_eq!(holiday::horizon(&app), [0.0; 2]);
    }

    #[test]
    fn nothing_is_drawn_until_the_machine_has_answered() {
        let mut app = App::bare();
        mount(&mut app);
        assert_eq!(here(&mut app), (false, false, false));
        app.window.set(ui_base::WindowFacts {
            software: Some(true),
            ..app.window.get()
        });
        sync(&mut app);
        assert!(matches!(app.part_mut::<State>().scene.here, Some(Scene::Still { .. })));
    }

    #[test]
    fn asked_to_hold_still_the_scene_is_a_picture() {
        let mut app = app(true);
        mount(&mut app);
        app.prefs.set("dray.holidayMoves", false);
        sync(&mut app);
        assert!(matches!(app.part_mut::<State>().scene.here, Some(Scene::Still { .. })));
    }
}
