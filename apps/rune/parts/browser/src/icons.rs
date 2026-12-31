//! Pages' own icons: fetched, or read out of their own address, drawn small on
//! a thread of their own, and let go of once nothing shows them.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use rune::{Color, El, Icon as Glyph, Pixels, el, icon};
use ui_base::App;

use crate::calls::web;
use crate::marks::drawn_svg;
use crate::web::{Tab, Web};

/// The four blocks of Dray's mark, `public/assets/icon-square-frame.svg`.
static MARK: Glyph = Glyph::svg(
    "dray-square-frame",
    r##"<svg viewBox="0 0 200 200" fill="currentColor"><path d="M122.004 0C125.603 0 128.52 2.92624 128.52 6.53595V18.3007C128.52 36.3492 143.108 50.9804 161.102 50.9804H173.484C177.083 50.9804 180 53.9066 180 57.5163V142.484C180 146.093 177.083 149.02 173.484 149.02H161.102C143.108 149.02 128.52 163.651 128.52 181.699V193.464C128.52 197.074 125.603 200 122.004 200H21.3258C21.1459 200 21 199.854 21 199.673V134.967C21 134.787 21.1459 134.641 21.3258 134.641H82.2541C100.249 134.641 114.836 120.009 114.836 101.961V98.0392C114.836 79.9907 100.249 65.3595 82.2541 65.3595H21.3258C21.1459 65.3595 21 65.2132 21 65.0327V0.326797C21 0.146312 21.1459 0 21.3258 0H122.004Z"/></svg>"##,
);

/// What stands for an extension, and for all of them: lucide's, which React draws none of.
pub static PUZZLE: Glyph = Glyph::svg(
    "lucide-puzzle",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/></svg>"##,
);

/// An icon is drawn at 14 points, an extension's at 20 in Settings; three device pixels to each is plenty.
const ICON_PX: u32 = 64;
/// Past any real icon, and a page can name whatever it likes as one.
const ICON_BYTES: usize = 1 << 20;
/// The same for one written into its own address, which is read on every frame.
const INLINE: usize = 1 << 19;
/// How many are held. A page can change its icon for as long as it is open.
const HELD: usize = 128;

/// On its way, or here, or none that will draw.
enum Icon {
    Loading,
    Ready(Pixels),
    Broken,
}

struct Held {
    icon: Icon,
    /// How many places draw it now. One that is drawn is never let go of.
    shown: usize,
    /// When it last came or went, in turns of [`Icons::turns`].
    used: u64,
}

/// Every icon held, by its address.
#[derive(Default)]
pub struct Icons {
    held: HashMap<u64, Held>,
    turns: u64,
    /// What a tab's icon was before the inline one it has now, which stands
    /// until that is drawn: a page that animates its icon would blink otherwise.
    before: HashMap<i64, String>,
}

impl Icons {
    fn ready(&self, url: &str) -> Option<&Pixels> {
        match &self.held.get(&id(url))?.icon {
            Icon::Ready(pixels) => Some(pixels),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn holds(&self, url: &str) -> bool {
        self.held.contains_key(&id(url))
    }

    #[cfg(test)]
    pub fn is_ready(&self, url: &str) -> bool {
        self.ready(url).is_some()
    }

    /// Counts one more place drawing `url`. True where it has to be loaded: one
    /// that failed is tried again each time it is drawn afresh, as an `<img>` is.
    fn show(&mut self, url: &str) -> bool {
        self.turns += 1;
        let held = self.held.entry(id(url)).or_insert(Held {
            icon: Icon::Broken,
            shown: 0,
            used: 0,
        });
        held.shown += 1;
        held.used = self.turns;
        let load = matches!(held.icon, Icon::Broken);
        if load {
            held.icon = Icon::Loading;
            self.trim();
        }
        load
    }

    fn hide(&mut self, url: &str) {
        self.turns += 1;
        if let Some(held) = self.held.get_mut(&id(url)) {
            held.shown = held.shown.saturating_sub(1);
            held.used = self.turns;
        }
    }

    fn land(&mut self, url: &str, icon: Icon) {
        if let Some(held) = self.held.get_mut(&id(url)) {
            held.icon = icon;
        }
    }

    /// Lets go of the ones out of sight longest.
    fn trim(&mut self) {
        while self.held.len() > HELD {
            let gone = self.held.iter().filter(|(_, h)| h.shown == 0);
            let Some(gone) = gone.min_by_key(|(_, h)| h.used).map(|(id, _)| *id) else {
                return;
            };
            self.held.remove(&gone);
        }
    }

    /// Notes a tab's icon changing, or with no `new`, the tab gone.
    pub fn turn(&mut self, old: &Tab, new: Option<&Tab>) {
        let inline = |t: &Tab| t.favicon.starts_with("data:") && drawable(&t.favicon);
        match new {
            Some(new) if new.favicon == old.favicon => {}
            Some(new) if inline(old) && inline(new) => {
                if self.ready(&old.favicon).is_some() {
                    self.before.insert(old.id, old.favicon.clone());
                }
            }
            _ => drop(self.before.remove(&old.id)),
        }
    }
}

fn id(url: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    hasher.finish()
}

/// Whether there is an icon to load at all. `data:,` is how a page says it has none.
fn drawable(url: &str) -> bool {
    let empty = |rest: &str| rest.find(',').is_some_and(|at| at + 1 == rest.len());
    let inline = url.strip_prefix("data:");
    !url.is_empty() && inline.is_none_or(|rest| !empty(rest) && rest.len() <= INLINE)
}

/// A tab's icon.
pub fn of_tab(app: &App, tab: &Tab, ink: Color) -> El {
    if tab.error.is_some() || tab.crashed {
        return mark(ink);
    }
    let icons = app.part::<Web>().map(|w| &w.icons);
    let before = icons.and_then(|i| i.ready(i.before.get(&tab.id)?));
    drawn(app, &tab.favicon, before, 14.0, || mark(ink))
}

/// A page's icon, or Dray's mark until one arrives or where the site has none.
/// It is asked for as it comes on screen, and never before.
pub fn favicon(app: &App, url: &str, ink: Color) -> El {
    drawn(app, url, None, 14.0, || mark(ink))
}

/// An extension's own icon, or a puzzle piece where it has none.
pub fn extension(app: &App, url: Option<&str>, size: f32, ink: Color) -> El {
    drawn(app, url.unwrap_or_default(), None, size, || {
        icon(&PUZZLE, size).color(ink)
    })
}

fn mark(ink: Color) -> El {
    icon(&MARK, 14.0).color(ink).opacity(0.6)
}

fn drawn(app: &App, url: &str, before: Option<&Pixels>, size: f32, none: impl FnOnce() -> El) -> El {
    if !drawable(url) {
        return none();
    }
    let held = app.part::<Web>().and_then(|w| w.icons.held.get(&id(url)));
    let pixels = match held.map(|h| &h.icon) {
        Some(Icon::Ready(pixels)) => Some(pixels),
        Some(Icon::Broken) => None,
        Some(Icon::Loading) | None => before,
    };
    let face = match pixels {
        Some(pixels) => el().size(size, size).radius(2.0).pixels(pixels),
        None => none(),
    };
    let (shown, gone) = (url.to_string(), url.to_string());
    el().key(format!("icon/{:x}", id(url)))
        .size(size, size)
        .child(face)
        .on_mount(move |app: &mut App, _| show(app, &shown))
        .on_unmount(move |app: &mut App, _| web(app).icons.hide(&gone))
}

fn show(app: &mut App, url: &str) {
    if !web(app).icons.show(url) {
        return;
    }
    let of = url.to_string();
    let load = async move {
        let icon = loaded(&of).await.map_or(Icon::Broken, Icon::Ready);
        (of, icon)
    };
    match app.handle() {
        Some(handle) => drop(loader().spawn(async move {
            let (url, icon) = load.await;
            handle.update(move |app, _| web(app).icons.land(&url, icon));
        })),
        // A snapshot has no later frame, and asks nobody.
        None if url.starts_with("data:") => {
            let (url, icon) = loader().block_on(load);
            web(app).icons.land(&url, icon);
        }
        None => web(app).icons.land(url, Icon::Broken),
    }
}

/// Apart from the app's own threads: a page chooses what is drawn here.
fn loader() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(2)
            .thread_name("favicons")
            .enable_all()
            .build()
            .expect("could not start the icons' runtime")
    })
}

async fn loaded(url: &str) -> Option<Pixels> {
    let bytes = match url.strip_prefix("data:") {
        Some(data) => data_url(data)?,
        None => fetch(url).await?,
    };
    let (w, h, rgba) = if std::str::from_utf8(&bytes).is_ok_and(|s| s.contains("<svg")) {
        // One that is slow to draw holds up no other page's.
        let draw = move || drawn_svg(&bytes, ICON_PX);
        tokio::task::spawn_blocking(draw).await.ok()??
    } else {
        let limits = rune::ImageLimits::default();
        rune::decode_rgba_scaled(bytes, ICON_PX, limits).await.ok()?
    };
    (w > 0 && h > 0).then(|| Pixels::from_rgba(w, h, rgba))
}

async fn fetch(url: &str) -> Option<Vec<u8>> {
    let sent = ui_base::dray_core::http()
        .get(url)
        .timeout(Duration::from_secs(15))
        .send();
    let mut reply = sent.await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > ICON_BYTES {
            return None;
        }
    }
    Some(bytes)
}

/// What follows `data:`, base64 or percent-encoded.
fn data_url(data: &str) -> Option<Vec<u8>> {
    let (kind, body) = data.split_once(',')?;
    let plain = unescaped(body);
    if !kind.ends_with(";base64") {
        return Some(plain);
    }
    // As a browser reads it: escaped or not, padded or not.
    let lenient = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let packed: Vec<u8> = plain.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
    GeneralPurpose::new(&base64::alphabet::STANDARD, lenient)
        .decode(packed)
        .ok()
}

fn unescaped(body: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let mut rest = body.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let hex = tail.get(..2).filter(|_| byte == b'%');
        let coded = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(coded.unwrap_or(byte));
        rest = if coded.is_some() { &tail[2..] } else { tail };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_data_url_is_no_icon() {
        for none in ["", "data:,", "data:image/png,"] {
            assert!(!drawable(none), "{none}");
        }
        // Nothing at all after the colon is broken rather than none.
        assert!(drawable("data:"));
        for some in [
            "data:image/png;base64,AA==",
            "https://a.dev/i.png",
            "data:text/plain,a,",
        ] {
            assert!(drawable(some), "{some}");
        }
    }

    #[test]
    fn an_inline_icon_is_read_either_way() {
        assert_eq!(data_url("image/png;base64,aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(
            data_url("image/svg+xml,%3Csvg%20a%3E").as_deref(),
            Some(&b"<svg a>"[..])
        );
        assert_eq!(data_url("text/plain,50%").as_deref(), Some(&b"50%"[..]));
        assert_eq!(data_url("nothing"), None);
        // Escaped, broken across lines or unpadded, as browsers take it.
        for loose in ["aGk%3D", "aGk", "aG\nk="] {
            assert_eq!(
                data_url(&format!("image/png;base64,{loose}")).as_deref(),
                Some(&b"hi"[..])
            );
        }
    }

    #[test]
    fn an_endless_inline_icon_is_not_drawn() {
        let long = |n: usize| format!("data:image/png,{}", "a".repeat(n));
        assert!(drawable(&long(1000)));
        assert!(!drawable(&long(INLINE)));
    }

    #[test]
    fn a_page_that_animates_its_icon_keeps_a_few_and_never_loses_one_on_screen() {
        let mut icons = Icons::default();
        assert!(icons.show("still"));
        icons.land("still", Icon::Ready(Pixels::from_rgba(1, 1, vec![0; 4])));
        for frame in 0..HELD * 3 {
            let url = format!("data:image/png,{frame}");
            assert!(icons.show(&url));
            icons.hide(&url);
        }
        assert_eq!(icons.held.len(), HELD);
        assert!(icons.ready("still").is_some());
        assert!(!icons.show("still"), "held already");
    }

    #[test]
    fn a_broken_icon_is_tried_again_when_drawn_afresh() {
        let mut icons = Icons::default();
        assert!(icons.show("a"));
        assert!(!icons.show("a"), "on its way");
        icons.land("a", Icon::Broken);
        assert!(icons.show("a"));
    }

    #[test]
    fn the_last_frame_stands_until_the_next_is_drawn() {
        let tab = |favicon: &str| Tab {
            id: 1,
            favicon: favicon.into(),
            ..Default::default()
        };
        let mut icons = Icons::default();
        let (one, two, three) = (
            tab("data:image/png,1"),
            tab("data:image/png,2"),
            tab("https://a.dev/i.png"),
        );
        icons.show(&one.favicon);
        icons.land(&one.favicon, Icon::Ready(Pixels::from_rgba(1, 1, vec![0; 4])));
        icons.turn(&one, Some(&two));
        assert_eq!(icons.before.get(&1), Some(&one.favicon));
        // Another site's icon is not this one's to wear.
        icons.turn(&two, Some(&three));
        assert!(icons.before.is_empty());
    }
}
