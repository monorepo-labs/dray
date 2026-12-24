//! Files uploaded to an issue, fetched through the server (`IssueAsset.tsx`).
//!
//! Linear serves an upload only with the reader's key, which the server holds,
//! so `fetch_issue_asset` answers the bytes. They are kept by address, a refusal
//! included: asking again on every redraw would be a request a frame. Only a new
//! generation, which Refresh and a new sign-in each start, asks again.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use serde::Deserialize;
use ui_base::icons::lucide;
use ui_base::kit::focus_ring;
use ui_base::rune::{
    Cursor, El, FileDialogOptions, Image, ImageCache, ImageLimits, LoopSpec, Tx, col, el, icon, probe_raster, row, text,
};
use ui_base::theme::Theme;
use ui_base::{Action, App, Notice, NoticeKind, Shown, fade, json, radius, type_};
use ui_markdown::Named;

/// What is kept of every upload read, the least recently shown going first: its
/// `data:` addresses, as React weighs them, and its pixels, which are many times
/// that. Under one budget a third screenshot would push out the first.
const BUDGET: usize = 32 * 1024 * 1024;
const PIXELS: usize = 96 * 1024 * 1024;
/// The widest a pane draws a picture sharp, in points, and the pixels to each.
/// A screenshot is decoded to that and no larger: whole, one can be 27MB.
const WIDEST: f32 = 1024.0;
const SCALE: f32 = 2.0;
/// The longest side Rune draws, in pixels.
const LONGEST: f32 = 8192.0;

/// `fetch_issue_asset`'s answer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wire {
    mime: String,
    data_url: String,
    bytes: u64,
}

pub struct Asset {
    bytes: u64,
    data_url: Arc<str>,
    /// `None` for what is no picture, or one that can't be read.
    picture: Option<Picture>,
}

impl Asset {
    /// The bytes of its address, and of its pixels.
    fn weight(&self) -> [usize; 2] {
        let pixels = self.picture.as_ref().map_or(0, |p| p.image.decoded_bytes());
        [self.data_url.len(), pixels]
    }
}

/// A picture ready to draw.
#[derive(Clone)]
struct Picture {
    image: Image,
    /// Its own width, before any scaling.
    width: f32,
}

struct Cached {
    generation: u64,
    asset: Option<Arc<Asset>>,
    used: u64,
}

#[derive(Default)]
pub struct Assets {
    cache: HashMap<String, Cached>,
    out: HashMap<String, u64>,
    /// How many cards on screen draw each address. One on screen is never dropped.
    shown: HashMap<String, usize>,
    clock: u64,
    images: Option<Arc<ImageCache>>,
}

impl Assets {
    /// Starts a card's read. Answers whether to ask the server.
    fn begin(&mut self, url: &str, generation: u64) -> bool {
        self.clock += 1;
        if let Some(held) = self.cache.get_mut(url).filter(|c| c.generation == generation) {
            held.used = self.clock;
            return false;
        }
        // Never joined to an older generation's request, whose refusal this one replaces.
        self.out.insert(url.into(), generation) != Some(generation)
    }

    /// A card on screen draws `url`, until [`Assets::release`].
    fn hold(&mut self, url: &str) {
        *self.shown.entry(url.into()).or_default() += 1;
    }

    fn release(&mut self, url: &str) {
        if let Some(cards) = self.shown.get_mut(url) {
            *cards -= 1;
            if *cards == 0 {
                self.shown.remove(url);
                self.trim();
            }
        }
    }

    fn land(&mut self, url: &str, asked: u64, now: u64, answer: Option<Asset>) {
        if self.out.get(url) == Some(&asked) {
            self.out.remove(url);
        }
        if asked != now {
            return;
        }
        self.clock += 1;
        let cached = Cached {
            generation: asked,
            asset: answer.map(Arc::new),
            used: self.clock,
        };
        self.cache.insert(url.into(), cached);
        self.trim();
    }

    fn trim(&mut self) {
        loop {
            let held = self.cache.values().filter_map(|c| c.asset.as_ref());
            let [addresses, pixels] = held.fold([0, 0], |[a, p], asset| {
                let [address, of] = asset.weight();
                [a + address, p + of]
            });
            if addresses <= BUDGET && pixels <= PIXELS {
                return;
            }
            let idle = self.cache.iter().filter(|(url, _)| !self.shown.contains_key(*url));
            let Some(oldest) = idle.min_by_key(|(_, c)| c.used).map(|(url, _)| url.clone()) else {
                return;
            };
            self.cache.remove(&oldest);
        }
    }

    /// What is held for `url`, and whether a newer answer is still awaited.
    /// The last one stays on a card while it is.
    fn at(&self, url: &str, generation: u64) -> (Option<Arc<Asset>>, bool) {
        let held = self.cache.get(url);
        let loading = held.is_none_or(|c| c.generation != generation);
        (held.and_then(|c| c.asset.clone()), loading)
    }

    /// Nothing is woken as one is decoded: [`decode`] waits, and landing it redraws.
    fn images(&mut self) -> Arc<ImageCache> {
        let made = || Arc::new(ImageCache::new(Arc::new(|| {})));
        self.images.get_or_insert_with(made).clone()
    }
}

fn generation(app: &App) -> u64 {
    ui_issues::data(app).generation()
}

/// The bytes behind a `data:` address.
fn bytes_of(data_url: &str) -> Option<Vec<u8>> {
    let coded = data_url.split_once(";base64,")?.1;
    base64::engine::general_purpose::STANDARD.decode(coded).ok()
}

/// Reads an answer, its picture decoded. Off the UI thread: an upload is up to 10MB.
fn decode(wire: Wire, images: &ImageCache) -> Asset {
    let bytes = wire.mime.starts_with("image/").then(|| bytes_of(&wire.data_url));
    Asset {
        bytes: wire.bytes,
        picture: bytes.flatten().and_then(|b| picture_of(b, &wire.mime, images)),
        data_url: wire.data_url.into(),
    }
}

/// `bytes` as a picture no larger than it is drawn, or `None` where it is none.
fn picture_of(bytes: Vec<u8>, mime: &str, images: &ImageCache) -> Option<Picture> {
    let size = probe_raster(&bytes, limits()).ok();
    let size = size.map(|i| i.upright_size.unwrap_or(i.encoded_size).map(|px| px as f32));
    let image = match size {
        Some([w, h]) if !moves(&bytes) || w.max(h) > LONGEST => {
            let fits = (WIDEST * SCALE / w).min(LONGEST / w.max(h)).min(1.0);
            images.load_scaled_with_limits(bytes, w.max(h) * fits, 1.0, limits())
        }
        // An animation is kept whole, since one scaled is its first frame alone.
        _ => images.load_mime(bytes, mime, WIDEST, 1.0),
    };
    image.wait().ok()?;
    let width = size.or(image.intrinsic_size()).map_or(1.0, |[w, _]| w);
    Some(Picture { image, width })
}

/// Rune refuses a picture over [`LONGEST`] a side. A whole page's screenshot can
/// be taller, so it is read under looser limits and scaled down to that.
fn limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_source_side(u32::from(u16::MAX))
        .with_max_source_pixels(200_000_000)
        .with_max_source_alloc(800_000_000)
}

/// Whether it is an animation: a GIF, or a WebP or PNG that says it is one.
fn moves(bytes: &[u8]) -> bool {
    let webp = bytes.starts_with(b"RIFF") && bytes.get(12..16) == Some(b"VP8X");
    let webp = webp && bytes.get(20).is_some_and(|flags| flags & 2 != 0);
    bytes.starts_with(b"GIF8") || webp || apng(bytes)
}

/// Whether a PNG's `acTL` comes before its pixels.
fn apng(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    while let Some((head, after)) = rest.split_first_chunk::<8>() {
        let [a, b, c, d, kind @ ..] = *head;
        match &kind {
            b"acTL" => return true,
            b"IDAT" => return false,
            _ => {}
        }
        let skip = (u32::from_be_bytes([a, b, c, d]) as usize).saturating_add(4);
        rest = after.get(skip..).unwrap_or_default();
    }
    false
}

fn load(app: &mut App, url: String) {
    let asked = generation(app);
    if !app.part_mut::<Assets>().begin(&url, asked) {
        return;
    }
    app.call("fetch_issue_asset", json!({ "url": url }), move |app, reply, _| {
        let land = move |app: &mut App, answer| {
            let now = generation(app);
            app.part_mut::<Assets>().land(&url, asked, now, answer);
        };
        let Some(wire) = reply.ok().and_then(|v| serde_json::from_value::<Wire>(v).ok()) else {
            return land(app, None);
        };
        let images = app.part_mut::<Assets>().images();
        let Some(handle) = app.handle() else {
            return land(app, Some(decode(wire, &images)));
        };
        std::thread::spawn(move || {
            let answer = decode(wire, &images);
            handle.update(move |app, _| land(app, Some(answer)));
        });
    });
}

/// `lib/format.ts`'s `formatBytes`.
fn format_bytes(n: u64) -> String {
    let short = |n: f64, unit: &str| {
        let said = format!("{n:.1}");
        format!("{} {unit}", said.strip_suffix(".0").unwrap_or(&said))
    };
    match n {
        0..=999 => format!("{n} B"),
        1_000..=999_999 => short(n as f64 / 1e3, "KB"),
        _ => short(n as f64 / 1e6, "MB"),
    }
}

/// A description with its uploads drawn in place.
pub fn description(app: &App, key: &str, source: &str) -> El {
    let doc = ui_markdown::Markdown::new(key, source).plain();
    let doc = if names_host(source) { doc.swapping(upload) } else { doc };
    doc.render(app)
}

const HOST: &str = "uploads.linear.app";

/// Whether `source` could name an upload. One that can't is not drawn anew each time.
fn names_host(source: &str) -> bool {
    let host = HOST.as_bytes();
    let mut spans = source.as_bytes().windows(host.len());
    spans.any(|w| w.eq_ignore_ascii_case(host))
}

/// Whether `url` is one of Linear's uploads. By the whole host, as Rust's
/// `is_upload` has it: `uploads.linear.app.evil.test` passes a prefix test.
fn is_upload(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    let port = if scheme.eq_ignore_ascii_case("https") {
        ":443"
    } else {
        ":80"
    };
    host.strip_suffix(port).unwrap_or(&host) == HOST
}

/// The card for an upload, and how wide it would like to be.
fn upload(app: &App, key: String, of: Named) -> Option<(El, f32)> {
    if !is_upload(of.url) {
        return None;
    }
    // Named by its address too: a place given another is another card, which
    // reads the new one and lets go of the old.
    Some(draw(app, &format!("{key}/{}", of.url), of))
}

fn draw(app: &App, key: &str, upload: Named) -> (El, f32) {
    let look = app.look();
    let now = generation(app);
    let (asset, loading) = app
        .part::<Assets>()
        .map_or((None, true), |assets| assets.at(upload.url, now));
    let picture = asset
        .as_ref()
        .and_then(|a| Some((a.picture.as_ref()?, a.data_url.clone())));
    let mut wide = 240.0;
    let shown = if upload.picture && loading {
        el().w_full()
            .h(96.0)
            .radius(radius::LG)
            .fill(fade(look.c.muted, 0.5))
            .looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0))
    } else if let Some((picture, src)) = picture.filter(|_| upload.picture) {
        wide = picture.width + 2.0;
        image(look, &upload, picture, src)
    } else {
        let name = if upload.name.is_empty() { "Image" } else { upload.name };
        file(look, name, asset, loading)
    };
    let [url, seen, gone] = [(); 3].map(|()| upload.url.to_string());
    let read = el()
        .key(format!("{key}/{now}"))
        .size(0.0, 0.0)
        .on_mount(move |app: &mut App, _: &mut Tx| load(app, url.clone()));
    let card = col()
        .key(key)
        .w_full()
        .on_mount(move |app: &mut App, _: &mut Tx| app.part_mut::<Assets>().hold(&seen))
        .on_unmount(move |app: &mut App, _: &mut Tx| app.part_mut::<Assets>().release(&gone))
        .child(shown)
        .child(read);
    (card, wide)
}

/// The picture at its own size, up to the pane's width. A press opens it over the window.
fn image(look: &Theme, upload: &Named, picture: &Picture, src: Arc<str>) -> El {
    let name = if upload.name.is_empty() { "Image" } else { upload.name };
    let opened = name.to_string();
    let shown = el()
        .key("picture")
        .role("button")
        .label(name)
        .w_full()
        .max_w(picture.width + 2.0)
        .px(1.0)
        .py(1.0)
        .radius(radius::LG)
        .border(1.0, look.c.border)
        .cursor(Cursor::ZoomIn)
        .child(el().w_full().pixels(picture.image.pixels()).radius(radius::LG - 1.0))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // The address is the whole picture, so it is copied out on a press alone.
            let opened = Shown {
                src: src.to_string(),
                name: opened.clone(),
                video: false,
            };
            let items = vec![opened];
            app.act(Action::ViewMedia { items, at: 0 }, tx);
        });
    row().w_full().child(focus_ring(look, shown))
}

/// The shape Linear draws a file in: its name, its size, and a download that
/// shows under the pointer. The whole row is the button.
fn file(look: &Theme, name: &str, asset: Option<Arc<Asset>>, loading: bool) -> El {
    let c = &look.c;
    let said = match &asset {
        _ if loading => "Loading…".into(),
        Some(asset) => format_bytes(asset.bytes),
        None => "Unavailable".into(),
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name).font(type_::CHAT).color(c.foreground).truncate())
        .child(text(said).font(type_::UI).color(c.muted_foreground));
    let card = row()
        .key("file")
        .role("button")
        .label(name)
        .help(name)
        .w_full()
        .items_center()
        .gap(12.0)
        .px(13.0)
        .py(11.0)
        .radius(radius::LG)
        .border(1.0, c.border)
        .child(icon(&lucide::FILE, 20.0).color(c.muted_foreground))
        .child(words);
    let Some(asset) = asset else {
        return card.disabled(true).cursor(Cursor::Default);
    };
    let (name, data_url) = (name.to_string(), asset.data_url.clone());
    let card = card
        .hover_group()
        .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
        .cursor(Cursor::Pointer)
        .child(
            icon(&lucide::DOWNLOAD, 16.0)
                .color(c.muted_foreground)
                .group_opacity(0.0, 1.0),
        )
        .on_press(move |_: &mut App, tx: &mut Tx| save(&name, data_url.clone(), tx));
    focus_ring(look, card)
}

/// Asks where, since there is no webview here to put it in Downloads.
fn save(name: &str, data_url: Arc<str>, tx: &mut Tx) {
    let options = FileDialogOptions {
        file_name: Some(name.replace(['/', '\\'], "_")),
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |app: &mut App, picked, tx| {
        let path = match picked {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => return not_saved(app, &format!("{e:?}"), tx),
        };
        let write = move || match bytes_of(&data_url) {
            Some(bytes) => std::fs::write(path, bytes).map_err(|e| e.to_string()),
            None => Err("Its contents could not be read.".into()),
        };
        let Some(handle) = app.handle() else {
            if let Err(e) = write() {
                not_saved(app, &e, tx);
            }
            return;
        };
        std::thread::spawn(move || {
            if let Err(e) = write() {
                handle.update(move |app, tx| not_saved(app, &e, tx));
            }
        });
    });
}

fn not_saved(app: &mut App, why: &str, tx: &mut Tx) {
    let card = Notice::new("asset", NoticeKind::IssueFailed, "Could not save the file");
    app.act(Action::Raise(card.detail(why)), tx);
}

#[cfg(test)]
mod tests {
    use ui_base::Value;
    use ui_base::rune::{Cx, Env, Runtime};

    use super::*;

    const URL: &str = "https://uploads.linear.app/1.png";

    fn asset() -> Option<Asset> {
        Some(Asset {
            bytes: 1,
            data_url: "data:text/plain;base64,aGk=".into(),
            picture: None,
        })
    }

    /// One whose address is short and whose pixels are just over a third of theirs.
    fn heavy() -> Option<Asset> {
        let side = (PIXELS as f32 / 3.0 / 4.0).sqrt() as u32 + 1;
        let image = ImageCache::new(Arc::new(|| {})).rgba(side, side, vec![0; (side * side * 4) as usize]);
        image.wait().unwrap();
        let picture = Some(Picture { image, width: 1.0 });
        Some(Asset { picture, ..asset()? })
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(w, h)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn picture(bytes: Vec<u8>) -> Option<Picture> {
        picture_of(bytes, "image/png", &ImageCache::new(Arc::new(|| {})))
    }

    fn answer(cmd: &str, args: &Value) -> ui_base::Reply {
        assert_eq!(cmd, "fetch_issue_asset");
        assert!(args["url"].is_string());
        let coded = base64::engine::general_purpose::STANDARD.encode(png(40, 20));
        Ok(json!({ "mime": "image/png", "dataUrl": format!("data:image/png;base64,{coded}"), "bytes": 1 }))
    }

    #[derive(Default)]
    struct Source(String);

    #[derive(Default)]
    struct Clock(f64);

    /// A pane drawing the description held in [`Source`].
    fn pane(app: App) -> Runtime<App> {
        let view = |app: &App, _: &mut Cx<App>| {
            let source = app.part::<Source>().map_or("", |s| &s.0);
            col().size(400.0, 600.0).child(description(app, "issue/1", source))
        };
        Runtime::new(app, view, (400.0, 600.0), Env::new(true, 1.0))
    }

    /// Draws `source` until what it replaced is gone, which takes Rune five frames.
    fn write(pane: &mut Runtime<App>, source: String) {
        pane.update(|app, _| app.part_mut::<Source>().0 = source);
        for _ in 0..10 {
            let at = &mut pane.state.part_mut::<Clock>().0;
            *at += 1.0 / 60.0;
            let at = *at;
            pane.frame(at);
        }
    }

    #[test]
    fn a_place_given_another_address_reads_it_and_lets_go_of_the_old() {
        let mut app = App::bare();
        app.answer_with(&["fetch_issue_asset"], answer);
        let mut pane = pane(app);
        let other = "https://uploads.linear.app/2.png";
        for url in [URL, other] {
            write(&mut pane, format!("Look:\n\n![a]({url})"));
            let assets = pane.state.part::<Assets>().unwrap();
            assert_eq!(assets.shown, HashMap::from([(url.to_string(), 1)]));
            assert!(assets.at(url, 0).0.is_some_and(|a| a.picture.is_some()));
            let elements = pane.elements();
            let drawn = elements.iter().filter(|e| e.key.as_deref() == Some("picture"));
            assert_eq!(drawn.count(), 1, "{url} is a picture");
        }
        write(&mut pane, "Nothing.".into());
        assert!(pane.state.part::<Assets>().unwrap().shown.is_empty());
    }

    #[test]
    fn only_linears_own_host_counts() {
        for url in ["https://uploads.linear.app/a", "HTTPS://Uploads.Linear.App:443/a"] {
            assert!(is_upload(url) && names_host(url), "{url}");
        }
        for other in [
            "https://uploads.linear.app.evil.test/a",
            "https://evil.test/uploads.linear.app",
            "https://uploads.linear.app@evil.test/a",
            "https://uploads.linear.app:8443/a",
            "/uploads.linear.app/a",
        ] {
            assert!(!is_upload(other), "{other}");
        }
        assert!(!names_host("https://x.test/a.png"));
    }

    #[test]
    fn a_picture_is_decoded_no_wider_than_it_is_drawn() {
        let held = picture(png(3456, 1944)).unwrap();
        assert_eq!(held.width, 3456.0);
        assert_eq!(held.image.size(), Some([2048, 1152]));
        // With its smaller copies, which are a third as much again.
        assert!((2048 * 1152 * 4..2048 * 1152 * 6).contains(&held.image.decoded_bytes()));
        assert_eq!(picture(png(40, 20)).unwrap().image.size(), Some([40, 20]));
    }

    #[test]
    fn a_whole_pages_screenshot_is_a_picture_too() {
        let held = picture(png(1200, 12_000)).unwrap();
        assert_eq!(held.width, 1200.0);
        assert_eq!(held.image.size().map(|[_, h]| h), Some(8192));
        assert!(picture(b"not one".to_vec()).is_none());
    }

    #[test]
    fn an_animation_is_told_from_a_still() {
        assert!(moves(b"GIF89a"));
        assert!(moves(b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02"));
        assert!(!moves(b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10"));
        assert!(!moves(b"RIFF\0\0\0\0WEBPVP8L"));
        let still = png(4, 4);
        assert!(!moves(&still));
        let mut apng = still[..33].to_vec();
        apng.extend(b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0crc!");
        apng.extend(&still[33..]);
        assert!(moves(&apng));
    }

    /// `IssueAsset.test.ts`.
    #[test]
    fn an_image_asked_for_again_on_a_new_sign_in_doesnt_take_the_old_ones_refusal() {
        let mut assets = Assets::default();
        assert!(assets.begin(URL, 0));
        assert!(assets.begin(URL, 1));
        assets.land(URL, 0, 1, None);
        assert!(assets.at(URL, 1).1, "still loading");
        assert!(!assets.begin(URL, 1), "asked for once");

        assets.land(URL, 1, 1, asset());
        let (held, loading) = assets.at(URL, 1);
        assert!(held.is_some() && !loading);
    }

    #[test]
    fn a_refusal_is_kept_until_the_next_generation() {
        let mut assets = Assets::default();
        assert!(assets.begin(URL, 0));
        assert!(!assets.begin(URL, 0), "one request for two cards");
        assets.land(URL, 0, 0, None);
        assert!(!assets.begin(URL, 0));
        assert!(assets.at(URL, 0).0.is_none());
        assert!(assets.begin(URL, 1));
    }

    #[test]
    fn the_oldest_goes_first_and_never_one_on_screen() {
        let mut assets = Assets::default();
        assets.hold("a");
        for url in ["a", "b", "c", "d"] {
            assets.begin(url, 0);
            assets.land(url, 0, 0, heavy());
        }
        let mut held: Vec<_> = assets.cache.keys().map(String::as_str).collect();
        held.sort_unstable();
        assert_eq!(held, ["a", "d"]);
        // Off screen it goes as any other does, once there is no room for it.
        assets.release("a");
        assert_eq!(assets.cache.len(), 2);
        assets.land("e", 0, 0, heavy());
        assert!(!assets.cache.contains_key("a"));
    }

    /// React would hold these for as long, and shows them at once on coming back.
    #[test]
    fn an_issues_screenshots_are_still_there_on_coming_back() {
        let mut assets = Assets::default();
        let urls = ["a", "b", "c", "d"];
        for url in urls {
            assets.hold(url);
            let picture = picture(png(3456, 1944));
            assets.land(url, 0, 0, asset().map(|a| Asset { picture, ..a }));
        }
        for url in urls {
            assets.release(url);
        }
        assert_eq!(assets.cache.len(), 4);
    }

    #[test]
    fn addresses_are_held_to_their_own_budget() {
        let mut assets = Assets::default();
        for url in ["a", "b", "c", "d"] {
            let data_url = "x".repeat(BUDGET / 3 + 1).into();
            assets.land(url, 0, 0, asset().map(|a| Asset { data_url, ..a }));
        }
        assert_eq!(assets.cache.len(), 2);
    }

    #[test]
    fn a_files_bytes_come_out_of_its_address() {
        let held = asset().unwrap();
        assert_eq!(bytes_of(&held.data_url).as_deref(), Some(&b"hi"[..]));
        assert_eq!(bytes_of("data:text/plain,hi"), None);
    }

    #[test]
    fn a_size_reads_as_the_other_lists_say_it() {
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1_000), "1 KB");
        assert_eq!(format_bytes(48_200), "48.2 KB");
        assert_eq!(format_bytes(2_000_000), "2 MB");
    }
}
