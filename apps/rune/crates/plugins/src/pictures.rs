use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine;
use rune::Pixels;
use rune::image::{Image, ImageCache, ImageError};
use ui_base::App;

use crate::Market;

/// The side a mark is drawn at, for the ones that are vectors.
const ICON: f32 = 20.0;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Listings' own marks, which arrive as `data:` URLs, and their authors' faces,
/// which GitHub serves. React leaves both to `<img>`.
#[derive(Default)]
pub struct Pictures {
    cache: Option<ImageCache>,
    icons: HashMap<String, Image>,
    faces: HashMap<String, Image>,
}

impl Pictures {
    /// A listing's `icon`, by the URL itself. Empty until decoded.
    pub fn icon(&self, url: &str) -> Option<&Pixels> {
        self.icons.get(url).map(Image::pixels)
    }

    /// A GitHub login's face. Empty until fetched, and for good where there is none.
    pub fn face(&self, login: &str) -> Option<&Pixels> {
        self.faces.get(login).map(Image::pixels)
    }

    /// Reads what the listings name and is not held, and tries a face that failed again.
    pub fn load(app: &mut App) {
        let handle = app.handle();
        let market = app.part_mut::<Market>();
        let listings = market.listings.as_deref().unwrap_or_default();
        let held = &mut market.pictures;
        // A snapshot has no network, so it draws the disc a face lands on.
        let faces = market.faces && handle.is_some();
        let cache = held.cache.get_or_insert_with(|| {
            ImageCache::new(Arc::new(move || {
                if let Some(handle) = &handle {
                    handle.update(|_, _| {});
                }
            }))
        });
        for l in listings {
            if let Some(url) = &l.icon
                && !held.icons.contains_key(url)
                && let Some((mime, bytes)) = data_url(url)
            {
                held.icons.insert(url.clone(), cache.load_mime(bytes, &mime, ICON, 2.0));
            }
            if !faces || l.kind != "sandbox" {
                continue;
            }
            if let Some(failed) = held.faces.get(&l.author).filter(|f| f.error().is_some()) {
                cache.evict(failed.id());
                held.faces.remove(&l.author);
            }
            if !held.faces.contains_key(&l.author) {
                held.faces.insert(l.author.clone(), fetch(cache, &l.author));
            }
        }
    }

    /// Gives a snapshot the face GitHub would.
    pub fn hold_face(&mut self, login: &str, bytes: &'static [u8]) {
        let cache = self.cache.get_or_insert_with(|| ImageCache::new(Arc::new(|| {})));
        let face = cache.load(bytes);
        if let Err(e) = face.wait() {
            log::error!("{login}'s face: {e}");
        }
        self.faces.insert(login.into(), face);
    }

    /// Waits for every mark, so a snapshot draws them on its first frame.
    pub fn settle(&self) {
        for icon in self.icons.values() {
            let _ = icon.wait();
        }
    }
}

fn data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let (mime, body) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
    Some((mime.into(), bytes))
}

fn fetch(cache: &ImageCache, login: &str) -> Image {
    let url = format!("https://github.com/{login}.png?size=32");
    let mut key = [0; 32];
    let mut hash = std::hash::DefaultHasher::new();
    url.hash(&mut hash);
    key[..8].copy_from_slice(&hash.finish().to_le_bytes());
    cache.fetch_keyed(key, move |max| {
        runtime()
            .block_on(get(&url, max))
            .map_err(|e| ImageError(format!("{url}: {e}")))
    })
}

async fn get(url: &str, max: usize) -> Result<Arc<[u8]>, String> {
    let ask = dray_core::http().get(url).timeout(FETCH_TIMEOUT).send();
    let reply = ask
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let bytes = reply.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("too big".into());
    }
    Ok(bytes.as_ref().into())
}

/// One for every fetch: the client's kept connections live on the runtime that opened them.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("could not start the pictures' runtime")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_url_is_its_type_and_bytes() {
        let (mime, bytes) = data_url("data:image/svg+xml;base64,PHN2Zy8+").unwrap();
        assert_eq!(
            (mime.as_str(), bytes.as_slice()),
            ("image/svg+xml", b"<svg/>".as_slice())
        );
        assert!(data_url("https://example.com/icon.png").is_none());
    }
}
