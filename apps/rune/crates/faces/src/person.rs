//! People: their initial, and over it their picture once one loads (`Avatar.tsx`,
//! `useAvatar.ts`, `lib/avatar.ts`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{El, ImageCache, Pixels, SurfaceFit, el, row, text};
use sha2::{Digest, Sha256};
use ui_theme::{Theme, type_};

/// The picture's side in pixels, as asked for.
const SIZE: u32 = 48;
/// Far past any 48-pixel picture: whatever is this long is not one.
const MOST: u64 = 2 << 20;
/// How long a picture the network lost waits before it is asked for again.
const AGAIN: Duration = Duration::from_secs(60);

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

/// A picture asked for once and kept while the app runs. Empty until it lands.
struct Photo {
    pixels: Pixels,
    asked: Instant,
    /// The network failed, which is not an answer.
    lost: Arc<AtomicBool>,
}

thread_local! {
    static PHOTOS: RefCell<HashMap<String, Photo>> = RefCell::default();
}

enum Answer {
    Picture(Vec<u8>),
    Nothing,
}

async fn get(url: &str) -> Result<Answer, Box<dyn std::error::Error + Send + Sync>> {
    let reply = dray_core::http()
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
    Ok(Answer::Picture(reply.bytes().await?.into()))
}

fn load(url: String, into: Pixels, lost: Arc<AtomicBool>) {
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
                return lost.store(true, Ordering::Relaxed);
            }
        };
        // Decoding blocks, and one bad picture must not hold up the rest.
        let _ = tokio::task::spawn_blocking(move || show(bytes, &into)).await;
    });
}

/// Decodes `bytes` into the picture on screen. What does not decode leaves the initial.
fn show(bytes: Vec<u8>, into: &Pixels) {
    let picture = ImageCache::new(Arc::new(|| {})).load(bytes);
    if picture.wait().is_ok()
        && let Some((w, h, rgba)) = picture.pixels().to_rgba()
    {
        into.set(w, h, rgba);
    }
}

fn photo(url: &str) -> Pixels {
    PHOTOS.with_borrow_mut(|kept| {
        if let Some(photo) = kept.get(url)
            && !(photo.lost.load(Ordering::Relaxed) && photo.asked.elapsed() > AGAIN)
        {
            return photo.pixels.clone();
        }
        let photo = Photo {
            pixels: Pixels::new(),
            asked: Instant::now(),
            lost: Arc::default(),
        };
        load(url.to_string(), photo.pixels.clone(), photo.lost.clone());
        let pixels = photo.pixels.clone();
        kept.insert(url.to_string(), photo);
        pixels
    })
}

fn disc(look: &Theme, name: &str, size: f32) -> El {
    let initial = name.chars().next().map(|c| c.to_uppercase().to_string());
    // 9px on the usual 16, whatever text sits around it.
    let em = (size * 9.0 / 16.0).round();
    let style = rune::TextStyle {
        size: em,
        line_height: em * 1.5,
        ..type_::TINY
    };
    row()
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

/// A person with no picture: their initial on a quiet disc.
pub fn person(look: &Theme, name: &str, size: f32) -> El {
    disc(look, name, size)
}

/// A person: their initial, and the picture at `url` over it once it loads. One that
/// never does leaves the initial.
pub fn person_photo(look: &Theme, name: &str, size: f32, url: Option<&str>) -> El {
    let disc = disc(look, name, size);
    match url {
        Some(url) => disc.child(over(&photo(url), size)),
        None => disc,
    }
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
