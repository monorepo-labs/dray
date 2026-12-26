//! People: their initial, and over it their picture once one loads (`Avatar.tsx`,
//! `useAvatar.ts`, `lib/avatar.ts`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::{El, ImageCache, ImageLimits, Pixels, SurfaceFit, el, row, text};
use sha2::{Digest, Sha256};
use ui_theme::{Theme, type_};

/// The picture's side in pixels, as asked for.
const SIZE: u32 = 48;
/// Far past any 48-pixel picture: whatever is this long is not one.
const MOST: u64 = 2 << 20;
/// The longest side kept, in pixels: sharp at the 28px one is drawn at most, on
/// a screen of any scale. GitHub's own addresses ask for no size and answer 460.
const SIDE: f32 = 96.0;
/// Pictures kept that no screen is drawing.
const HELD: usize = 256;

/// The account in `12345+login@users.noreply.github.com`, the address GitHub hands out.
fn github_account(email: &str) -> Option<&str> {
    let (local, host) = email.split_once('@')?;
    let (id, login) = local.split_once('+')?;
    let digits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    (digits && !login.is_empty() && host.eq_ignore_ascii_case("users.noreply.github.com")).then_some(id)
}

/// The picture for a commit author's email: GitHub's own where the address names an
/// account outright, else Gravatar's, which answers 404 where there is none. None for no
/// address.
pub fn avatar_url(email: &str) -> Option<String> {
    let email = email.trim();
    if let Some(id) = github_account(email) {
        return Some(format!("https://avatars.githubusercontent.com/u/{id}?s={SIZE}"));
    }
    if email.is_empty() {
        return None;
    }
    let hash = Sha256::digest(email.to_lowercase().as_bytes());
    let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("https://gravatar.com/avatar/{hash}?s={SIZE}&d=404"))
}

/// A picture asked for when first seen, and kept while it is drawn. Empty until it lands.
#[derive(Default)]
struct Photo {
    pixels: Pixels,
    /// Asked for, and not lost on the way.
    asked: Arc<AtomicBool>,
    /// Which draw was its last, of all of theirs.
    drawn: Cell<u64>,
}

#[derive(Default)]
struct Photos {
    of: HashMap<String, Rc<Photo>>,
    draws: u64,
}

thread_local! {
    static PHOTOS: RefCell<Photos> = RefCell::default();
}

enum Answer {
    Picture(Vec<u8>),
    Nothing,
}

async fn get(url: &str) -> Result<Answer, Box<dyn std::error::Error + Send + Sync>> {
    let mut reply = dray_core::http()
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    if reply.status().is_server_error() {
        return Err(reply.status().to_string().into());
    }
    if !reply.status().is_success() || reply.content_length().is_some_and(|n| n > MOST) {
        return Ok(Answer::Nothing);
    }
    // One sent in chunks names no length.
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MOST {
            return Ok(Answer::Nothing);
        }
    }
    Ok(Answer::Picture(bytes))
}

fn load(url: String, into: Pixels, asked: Arc<AtomicBool>) {
    static LOADER: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    let loader = LOADER.get_or_init(|| {
        let built = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("photos")
            .enable_all()
            .build();
        built.inspect_err(|e| log::error!("no pictures of people: {e}")).ok()
    });
    let Some(loader) = loader else { return };
    loader.spawn(async move {
        let bytes = match get(&url).await {
            Ok(Answer::Picture(bytes)) => bytes,
            Ok(Answer::Nothing) => return,
            Err(e) => {
                log::info!("a picture did not load: {e}");
                return asked.store(false, Ordering::Relaxed);
            }
        };
        // Decoding blocks, and one bad picture must not hold up the rest.
        let _ = tokio::task::spawn_blocking(move || show(bytes, &into)).await;
    });
}

/// Decodes `bytes` into the picture on screen. What does not decode leaves the initial.
fn show(bytes: Vec<u8>, into: &Pixels) {
    let once = ImageLimits::new().with_mips(false);
    let picture = ImageCache::new(Arc::new(|| {})).load_scaled_with_limits(bytes, SIDE, 1.0, once);
    if picture.wait().is_ok()
        && let Some((w, h, rgba)) = picture.pixels().to_rgba()
    {
        into.set(w, h, rgba);
    }
}

fn photo(url: &str) -> Rc<Photo> {
    PHOTOS.with_borrow_mut(|kept| kept.photo(url))
}

impl Photos {
    fn photo(&mut self, url: &str) -> Rc<Photo> {
        self.draws += 1;
        if !self.of.contains_key(url) {
            self.make_room();
        }
        let photo = self.of.entry(url.to_string()).or_default();
        photo.drawn.set(self.draws);
        photo.clone()
    }

    /// Lets go of the pictures unseen the longest. One on screen is held by its own
    /// element and never goes, or a list longer than `HELD` would ask for ever.
    fn make_room(&mut self) {
        while self.of.len() >= HELD {
            let idle = self.of.iter().filter(|(_, photo)| Rc::strong_count(photo) == 1);
            let oldest = idle.min_by_key(|(_, photo)| photo.drawn.get());
            let Some(url) = oldest.map(|(url, _)| url.clone()) else {
                return;
            };
            self.of.remove(&url);
        }
    }
}

impl Photo {
    /// Fetches it, once. One the network lost is asked for again when next seen.
    fn ask(&self, url: &str) {
        if !self.asked.swap(true, Ordering::Relaxed) {
            load(url.to_string(), self.pixels.clone(), self.asked.clone());
        }
    }
}

/// A person with no picture: their initial on a quiet disc.
pub fn person(look: &Theme, name: &str, size: f32) -> El {
    // 9px on the usual 16, as every size but one has it.
    person_lettered(look, name, size, (size * 9.0 / 16.0).round())
}

/// A person whose initial is not of the usual size for the disc.
pub fn person_lettered(look: &Theme, name: &str, size: f32, letter: f32) -> El {
    let initial = name.chars().next().map(|c| c.to_uppercase().to_string());
    let style = rune::TextStyle {
        size: letter,
        line_height: type_::line(letter * 1.5),
        ..type_::TINY
    };
    row()
        .a11y_hidden()
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(look.c.muted)
        .child(
            text(initial.unwrap_or_default())
                .font(style)
                .color(look.c.muted_foreground),
        )
}

/// A person: their initial, and the picture at `url` over it once it loads. One that
/// never does leaves the initial.
pub fn person_photo(look: &Theme, name: &str, size: f32, url: Option<&str>) -> El {
    pictured(person(look, name, size), size, url)
}

/// Puts the picture at `url` over a [`person_lettered`] of `size`.
pub fn pictured(person: El, size: f32, url: Option<&str>) -> El {
    let Some(url) = url else { return person };
    let photo = photo(url);
    // Its own key, so another person in its place is seen afresh.
    let picture = over(&photo.pixels, size).key(format!("photo/{url}"));
    let url = url.to_string();
    // Seen through a picture with clear parts, they would read as part of it.
    let person = if photo.pixels.size() == (0, 0) {
        person
    } else {
        el().a11y_hidden().size(size, size)
    };
    person.child(picture.on_visible_any(move |on, tx| {
        if on {
            photo.ask(&url);
        }
        tx.live_only();
    }))
}

fn over(picture: &Pixels, size: f32) -> El {
    el().absolute(0.0, 0.0)
        .size(size, size)
        .radius(size / 2.0)
        .pixels_fit(picture, SurfaceFit::Fill)
}

#[cfg(test)]
#[path = "person_tests.rs"]
mod tests;
