//! Recordings played where a message names them, thumbnails, and the viewer
//! that lays a message's pictures and recordings over the whole window
//! (`VideoPlayer.tsx`, `ProofVideo.tsx`, `ImageLightbox.tsx`).
//!
//! Others reach it by [`Place::Player`], [`Place::Thumb`] and
//! [`Action::ViewMedia`].

mod clips;
mod pictures;
mod player;
#[cfg(test)]
mod tests;
mod thumb;
mod viewer;

use rune::{El, KeyEvent, LoopSpec, Transition, Tx, Waker, el};
use ui_base::{Action, App, MediaItem, Part, Place};

pub struct Media;

/// What the part remembers.
#[derive(Default)]
struct State {
    clips: clips::Clips,
    pictures: pictures::Pictures,
    viewer: Option<viewer::Viewer>,
    full: Option<player::Full>,
}

impl Part for Media {
    fn id(&self) -> &'static str {
        "media"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Player(id, items, at) => Some(player::inline(app, id, items, at)),
            Place::Thumb(item) => Some(tile(app, item)),
            Place::Overlay => {
                app.float(|layer| {
                    viewer::draw(app, layer);
                    player::full(app, layer);
                });
                None
            }
            _ => None,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        viewer::key(key, app, tx)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        let Action::ViewMedia { items, at } = action else {
            return false;
        };
        viewer::open(app, items.clone(), *at, tx);
        true
    }
}

/// A thumbnail in a message, which loads as it comes on screen.
fn tile(app: &App, item: &MediaItem) -> El {
    let (wanted, gone) = (item.clone(), thumb::clip_key("thumb", &item.src));
    el().key(gone.clone())
        .w_full()
        .h_full()
        .child(thumb::thumb(app, "thumb", item, 0.0))
        .on_mount(move |app: &mut App, _: &mut Tx| thumb::want(app, "thumb", &wanted))
        .on_unmount(move |app: &mut App, _: &mut Tx| app.part_mut::<State>().clips.hide(&gone))
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Redraws, from whichever thread a decode lands on.
fn waker(app: &App) -> Waker {
    match app.handle() {
        Some(handle) => std::sync::Arc::new(move || {
            handle.update(|app, _| app.part_mut::<State>().clips.learn());
        }),
        None => std::sync::Arc::new(|| {}),
    }
}

/// Reached by Tab and pressed by Space or Return, as every `<button>` is.
fn button(e: El) -> El {
    e.role("button").focusable(true).press_on_return()
}

/// Tailwind's `animate-pulse`.
fn pulse() -> El {
    let ease = rune::Easing::cubic(0.4, 0.0, 0.6, 1.0);
    el().transition(Transition::none())
        .looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0).easing(ease))
}
