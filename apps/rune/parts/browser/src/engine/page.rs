//! A tab's page in its pane: the live one, or the last frame from before an
//! agent laid it out at another size.

use std::collections::hash_map::Entry;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use rune::{El, Mods, Pixels, SurfaceFit, Tx, el};
use serde_json::{Value, json};
use ui_base::App;
use ui_base::pages::Size;

use super::{Engine, engine, find, find_mut, refused, tell_tier};
use crate::calls::web;

const KEY: &str = "web-page";
/// How long a page waits to be laid out anew for the picture that covers it.
const COVER: Duration = Duration::from_millis(400);

/// The key of the element that takes a page's keys, as [`ui_pages::Pages::view`] names it.
pub fn focus_key(page: u64) -> String {
    format!("{KEY}-{page}-page")
}

/// Whether a page has the keyboard.
pub fn has_keys(tx: &Tx) -> bool {
    let page = |on: &str| on.starts_with(&format!("{KEY}-")) && on.ends_with("-page");
    tx.focused().is_some_and(page)
}

/// The modifiers held have changed, which a page with the keyboard hears too.
pub fn hold(app: &mut App, held: Mods) {
    if let Some(engine) = find_mut(app) {
        engine.pages.hold(KEY, held);
    }
}

/// A frame a pane holds on to while the page behind it is any size.
#[derive(Default)]
pub struct Held {
    still: Option<Pixels>,
    /// When the picture was asked for, while it is still on its way.
    asked: Option<Instant>,
    /// The size to lay out at once it lands.
    next: Option<Option<Size>>,
}

/// The page of a session's tab, for the pane that shows it.
pub fn view(app: &App, session: &str, tab: i64) -> Option<El> {
    let id = i32::try_from(tab).ok()?;
    let engine_ = find(app)?;
    let tab = engine_.tabs.get(id).filter(|t| t.session == session)?;
    let held = engine_.held.get(&id);
    // Again here: `frame` knew only how the frame before this one was drawn.
    tell_tier(engine_, app.window.get());
    // Drawn, the page would take this pane's size from the agent that set another.
    let waits = held.is_some_and(|h| h.asked.is_some()) && engine_.laid.contains_key(&id);
    let covered = held.filter(|h| h.asked.is_none());
    let page = match (covered, tab.page.filter(|_| !waits)) {
        (Some(held), _) => {
            let still = held.still.as_ref();
            still.map(|still| el().w_full().h_full().pixels_fit(still, SurfaceFit::Fit))
        }
        (None, Some(page)) => Some(engine_.pages.view(
            KEY,
            page,
            app.window.get().scale,
            app.zoom() as f32,
            |app: &mut App| &mut engine(app).pages,
            |app| engine(app).pages.host_mut(),
            |_, _| {},
        )),
        (None, None) => None,
    };
    let frame = el().key(format!("{KEY}/{id}")).w_full().grow(1.0).min_h(0.0);
    let session = session.to_string();
    let frame = frame
        .on_mount(move |app: &mut App, _: &mut Tx| {
            let Some(e) = find_mut(app) else { return };
            *e.shown.entry(id).or_default() += 1;
            e.came(id);
            // Saved on an address nothing here opens, it has no page to say so.
            let asleep = e.tabs.get(id).filter(|t| t.page.is_none() && !t.of_extension());
            if let Some(why) = asleep.and_then(|t| refused(&t.url).err()) {
                web(app).errors.insert(session.clone(), why);
            }
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            if let Some(e) = find_mut(app) {
                let left = e.shown.remove(&id).unwrap_or_default().saturating_sub(1);
                if left > 0 {
                    e.shown.insert(id, left);
                }
                e.show();
            }
        })
        .on_layout(move |app: &mut App, [_, _, w, h]: [f32; 4]| {
            // Under Settings a pane has no room, and a page opened then would get none either.
            if w < 1.0 || h < 1.0 {
                return;
            }
            let (zoom, scale) = (app.zoom() as f32, app.window.get().scale);
            if let Some(e) = find_mut(app) {
                e.room = (w * zoom, h * zoom, scale);
                e.rooms.insert(id, e.room);
            }
        });
    Some(frame.children(page))
}

impl Engine {
    /// A tab came on screen.
    fn came(&mut self, id: i32) {
        self.tabs.change(id, |t| t.readers = true);
        if let Err(e) = self.wake(id) {
            log::debug!("browser tab {id}: {e}");
        }
        if let Some(page) = self.page_of(id) {
            // Its buttons wait again: a click meant for what was here before is not an answer.
            self.pages.host_mut().rearm_tab_prompts(page);
        }
        if self.held.get(&id).is_some_and(|h| h.still.is_none()) {
            self.picture(id);
        }
        self.show();
    }

    /// Tells the engine which pages are on screen. The others stop painting, and learn they
    /// are hidden. `shown` itself stays as it was: a tab only out of sight is not one to discard.
    pub(super) fn show(&mut self) {
        let ids = self.shown.keys().filter(|_| !self.away);
        let pages: Vec<u64> = ids.filter_map(|id| self.page_of(*id)).collect();
        self.pages.show(&pages);
        self.soon();
    }

    /// Lays a page out at `size`, or at its pane's own.
    pub(super) fn size(&mut self, id: i32, size: Option<Size>) {
        if let Some(held) = self.held.get_mut(&id).filter(|h| h.asked.is_some()) {
            held.next = Some(size);
            return;
        }
        match size {
            Some(size) => drop(self.laid.insert(id, size)),
            None => drop(self.laid.remove(&id)),
        }
        self.fit(id);
    }

    pub(super) fn fit(&mut self, id: i32) {
        let Some(page) = self.page_of(id) else { return };
        let (w, h, scale) = match self.laid.get(&id) {
            Some(size) => (size.width as f32, size.height as f32, size.scale as f32),
            None => self.rooms.get(&id).copied().unwrap_or(self.room),
        };
        self.pages.host_mut().embed_resize(page, w, h, scale);
    }

    /// Covers a page with the frame it shows now, or takes the cover off.
    pub(super) fn hold(&mut self, id: i32, on: bool) {
        if !on {
            let next = self.held.remove(&id).and_then(|h| h.next);
            next.into_iter().for_each(|size| self.size(id, size));
        } else if let Entry::Vacant(held) = self.held.entry(id) {
            held.insert(Held::default());
            if self.shown.contains_key(&id) {
                self.picture(id);
            }
        }
    }

    /// Asks for the frame to hold. The page keeps its size until that lands, or
    /// for as long as anybody would wait for it.
    fn picture(&mut self, id: i32) {
        let handle = self.handle.clone();
        let land = move |reply: Result<Value, String>| {
            let mut still = reply.ok().and_then(|v| picture_of(&v));
            handle.update(move |app: &mut App, _| {
                find_mut(app).into_iter().for_each(|e| e.covered(id, still.take()));
            });
        };
        // A decode is long enough to be felt.
        let land = move |reply| drop(std::thread::spawn(move || land(reply)));
        let Some(page) = self.page_of(id) else { return };
        let shot = json!({ "format": "jpeg", "quality": 60 });
        match self.pages.cdp(page, "Page.captureScreenshot", shot) {
            Ok(call) => {
                self.waiting.insert(call, Box::new(land));
                let held = self.held.entry(id).or_default();
                held.asked = Some(Instant::now());
                self.later(COVER, move |e| {
                    let late = e.held.get(&id).and_then(|h| h.asked);
                    if late.is_some_and(|at| at.elapsed() >= COVER) {
                        e.covered(id, None);
                    }
                });
            }
            Err(e) => log::debug!("browser tab {id}: {e}"),
        }
    }

    fn covered(&mut self, id: i32, still: Option<Pixels>) {
        let Some(held) = self.held.get_mut(&id) else { return };
        held.asked = None;
        held.still = still.or(held.still.take());
        match held.next.take() {
            Some(size) => self.size(id, size),
            // Drawn until now, it may have taken the pane's size back.
            None => self.fit(id),
        }
        self.soon();
    }
}

fn picture_of(reply: &Value) -> Option<Pixels> {
    let bytes = BASE64_STANDARD.decode(reply["data"].as_str()?).ok()?;
    let read = rune::decode_rgba_scaled(Arc::<[u8]>::from(bytes), 8192, rune::ImageLimits::default());
    let (w, h, rgba) = futures::executor::block_on(read).ok()?;
    Some(Pixels::from_rgba(w, h, rgba))
}
