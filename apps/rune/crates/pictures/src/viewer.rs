//! Which pictures and recordings the full-window viewer steps through, and the
//! one it is on (`MessageMedia` in `ImageGallery.tsx`). [`PictureViewer`] hosts
//! it, and `parts/media` draws it.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, Tx};
use ui_base::{Action, App, Part, Place, Shown};

use crate::cache::{View, viewed_around};
use crate::load::{self, Drawing, Pictures, copy_failed, copy_id};
use crate::{Media, Picture, Room, near};

/// One message's pictures and recordings, in the order it draws them. Each adds
/// itself as it is drawn, and clicking any opens a viewer over them all: an
/// agent puts a screenshot under each paragraph that describes it, and a viewer
/// holding only the one clicked is a close and a reopen per picture.
///
/// Made afresh whenever the message is drawn, so a message kept behind a
/// `rune::memo` keeps the one its rows were built with.
#[derive(Clone, Default)]
pub struct MediaSet(Rc<RefCell<Vec<Placed>>>);

#[derive(Clone)]
struct Placed {
    /// What it is mounted as, which tells it from another of the same file.
    copy: String,
    media: Media,
}

impl Placed {
    /// It is in its place in the message as words, having no picture to show.
    fn broken(&self, app: &App) -> bool {
        copy_failed(app, &self.copy)
    }
}

impl MediaSet {
    /// Adds the next one, drawn as `id`, and answers its place.
    pub fn add(&self, id: &str, media: Media) -> usize {
        let copy = copy_id(id, media.path());
        self.0.borrow_mut().push(Placed { copy, media });
        self.0.borrow().len() - 1
    }

    /// What the message holds, less what turned out to be missing, and where the
    /// one at `place` sits among it, for [`Place::Player`]. Ask once every one is
    /// added: a player among others opens the viewer rather than going full screen.
    pub fn shown(&self, app: &App, place: usize) -> Option<(Vec<Shown>, usize)> {
        let on = self.0.borrow().get(place)?.copy.clone();
        let (items, at) = self.whole(app, &on);
        let found = items.get(at).is_some_and(|item| item.copy == on);
        found.then(|| (items.iter().map(|item| item.media.shown()).collect(), at))
    }

    /// Opens the viewer on the one at `place`, leaving out those with nothing to
    /// draw. `opener` is the element that gets the focus back.
    pub fn open(&self, app: &mut App, place: usize, opener: &str) {
        let on = self.0.borrow().get(place).cloned();
        if let Some(on) = on.filter(|item| !item.broken(app)) {
            let (items, at) = self.whole(app, &on.copy);
            Viewer::start(app, items, at, opener);
        }
    }

    /// One of these came on the page. A viewer already open on this message
    /// takes it in, staying on the one it shows. True where it did.
    pub fn joined(&self, app: &mut App) -> bool {
        let viewer = &app.part_mut::<Pictures>().viewer;
        let on = viewer.items.get(viewer.at).map(|item| item.copy.clone());
        let Some(on) = on.filter(|_| viewer.open) else {
            return false;
        };
        if !self.0.borrow().iter().any(|item| item.copy == on) {
            return false;
        }
        let (items, at) = self.whole(app, &on);
        let viewer = &mut app.part_mut::<Pictures>().viewer;
        let more = items.len() != viewer.items.len();
        if more {
            (viewer.items, viewer.at) = (items, at);
            hold(app);
        }
        more
    }

    /// Those with something to draw, and the place of copy `on` among them.
    fn whole(&self, app: &App, on: &str) -> (Vec<Placed>, usize) {
        let items = self.0.borrow();
        let whole: Vec<_> = items.iter().filter(|item| !item.broken(app)).cloned().collect();
        let at = whole.iter().position(|item| item.copy == on).unwrap_or(0);
        (whole, at)
    }
}

/// The set being looked at, and where in it. `parts/media` draws it, and says
/// where the reader steps to with [`Action::Viewer`].
#[derive(Default)]
pub struct Viewer {
    items: Vec<Placed>,
    at: usize,
    open: bool,
    opener: String,
}

/// Puts the viewer a picture opened over the window.
pub struct PictureViewer;

impl Part for PictureViewer {
    fn id(&self) -> &'static str {
        "pictures"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let viewer = &app.part::<Pictures>()?.viewer;
        if !matches!(place, Place::Overlay) || !viewer.open {
            return None;
        }
        let items: Vec<_> = viewer.items.iter().map(|item| item.media.shown()).collect();
        app.draw(Place::Viewer(&items, viewer.at))
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        // Not `||`: each has something to note.
        near::frame(app) | load::see_gpu(app)
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        if let Action::WindowShown(shown) = action {
            load::window_shown(app, *shown);
        }
        // Another list's viewer is that list's to move.
        if !app.part::<Pictures>().is_some_and(|p| p.viewer.open) {
            return false;
        }
        match action {
            Action::Viewer(Some(src)) => Viewer::show(app, src),
            Action::Viewer(None) => Viewer::close(app, tx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
impl Viewer {
    pub(crate) fn items(&self) -> impl ExactSizeIterator<Item = &Media> {
        self.items.iter().map(|item| &item.media)
    }

    pub(crate) fn at(&self) -> usize {
        self.at
    }
}

impl Viewer {
    /// Opens on `items[at]`. `opener` is the element that gets the focus back.
    pub fn open(app: &mut App, items: Vec<Media>, at: usize, opener: &str) {
        let alone = |media| Placed {
            copy: String::new(),
            media,
        };
        Viewer::start(app, items.into_iter().map(alone).collect(), at, opener);
    }

    fn start(app: &mut App, items: Vec<Placed>, at: usize, opener: &str) {
        if items.is_empty() {
            return;
        }
        let viewer = &mut app.part_mut::<Pictures>().viewer;
        viewer.at = at.min(items.len() - 1);
        viewer.items = items;
        viewer.open = true;
        viewer.opener = opener.into();
        hold(app);
    }

    fn show(app: &mut App, src: &str) {
        let viewer = &mut app.part_mut::<Pictures>().viewer;
        if let Some(at) = viewer.items.iter().position(|item| item.media.shown().src == src) {
            viewer.at = at;
            hold(app);
        }
    }

    /// Shuts it and gives the focus back to what opened it.
    fn close(app: &mut App, tx: &mut Tx) {
        let viewer = &mut app.part_mut::<Pictures>().viewer;
        if std::mem::take(&mut viewer.open) {
            tx.return_focus(viewer.opener.clone(), false);
            hold(app);
        }
    }

    /// The pictures to keep loaded: the one on show and a step either way.
    fn wanted(&self) -> Vec<Picture> {
        if !self.open {
            return Vec::new();
        }
        let around = viewed_around(self.items.len(), self.at);
        let near = self.items.iter().enumerate().filter(|(i, _)| around.contains(i));
        near.filter_map(|(_, item)| item.media.picture().cloned()).collect()
    }
}

/// Loads what the viewer wants now and lets the rest go.
fn hold(app: &mut App) {
    let viewer = &app.part_mut::<Pictures>().viewer;
    let want = viewer.wanted();
    let on = viewer.items.get(viewer.at).map(|item| item.media.path().to_string());
    keep(app, "viewer", &want, on.as_deref());
}

/// The most of the window a viewer draws a picture over.
const VIEWED: f32 = 0.8;

/// Keeps `pictures` read for `who`, and lets go of what it kept before: the one
/// on show is `on`, and the rest are what it steps to next. None is read again,
/// since a viewer shows what is on the page.
pub fn keep(app: &mut App, who: &'static str, pictures: &[Picture], on: Option<&str>) {
    let copy = |key: &str| format!("{who}/{key}");
    for picture in pictures {
        let key = &picture.key;
        let view = if on == Some(key) { View::Visible } else { View::Viewing };
        let kept = app.part_mut::<Pictures>().kept.entry(who).or_default();
        if kept.insert(key.clone()) {
            let drawing = Drawing {
                room: Room::Window(VIEWED),
                probe: false,
                asks: false,
                border: 0.0,
            };
            load::hold(app, picture, &copy(key), None, view, drawing);
        } else {
            load::see(app, &copy(key), view);
        }
    }
    let kept = app.part_mut::<Pictures>().kept.entry(who).or_default();
    let left: Vec<_> = kept.extract_if(|key| !pictures.iter().any(|p| p.key == *key)).collect();
    for key in left {
        load::unmount(app, &copy(&key));
    }
    load::settle(app);
}

/// Picture `key` turned out to be missing: a message's viewer leaves it out,
/// going to the first where that was the one on show. A row's keeps its place.
pub(crate) fn lost(app: &mut App, key: &str) {
    let viewer = &mut app.part_mut::<Pictures>().viewer;
    let is_it = |item: &Placed| !item.copy.is_empty() && item.media.picture().is_some_and(|p| p.key == key);
    if !viewer.open || !viewer.items.iter().any(is_it) {
        return;
    }
    let on = is_it(&viewer.items[viewer.at]);
    let before = viewer.items[..viewer.at].iter().filter(|i| is_it(i)).count();
    viewer.at = if on { 0 } else { viewer.at - before };
    viewer.items.retain(|item| !is_it(item));
    viewer.open = !viewer.items.is_empty();
    hold(app);
}

#[cfg(test)]
#[path = "tests/viewer.rs"]
mod tests;
