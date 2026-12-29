use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune::Pixels;
use rune::image::{Image, ImageCache, ImageError};
use ui_base::App;

use crate::Market;

const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Listings' authors' faces, which GitHub serves.
#[derive(Default)]
pub struct Pictures {
    cache: Option<ImageCache>,
    faces: HashMap<String, Image>,
}

impl Pictures {
    /// A GitHub login's face. Empty until fetched, and for good where there is none.
    pub fn face(&self, login: &str) -> Option<&Pixels> {
        self.faces.get(login).map(Image::pixels)
    }

    /// Fetches the faces not held, and tries one that failed again.
    pub fn load(app: &mut App) {
        let handle = app.handle();
        let market = app.part_mut::<Market>();
        let listings = market.listings.as_deref().unwrap_or_default();
        let held = &mut market.pictures;
        // A snapshot has no network, so it draws the disc a face lands on.
        if !market.faces || handle.is_none() {
            return;
        }
        let cache = held.cache.get_or_insert_with(|| {
            ImageCache::new(Arc::new(move || {
                if let Some(handle) = &handle {
                    handle.update(|_, _| {});
                }
            }))
        });
        for l in listings.iter().filter(|l| l.kind == "sandbox") {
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
