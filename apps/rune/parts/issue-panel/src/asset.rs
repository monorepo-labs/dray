//! Files uploaded to an issue, fetched through the server (`IssueAsset.tsx`).
//!
//! Linear serves an upload only with the reader's key, which the server holds,
//! so `fetch_issue_asset` answers the bytes. They are kept by address, a refusal
//! included: asking again on every redraw would be a request a frame. Only a new
//! generation, which Refresh and a new sign-in each start, asks again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use serde::Deserialize;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, focus_ring, headless, kbd};
use ui_base::rune::{
    Color, Cursor, El, FileDialogOptions, Image, ImageCache, LoopSpec, Transition, Tx, col, el, icon, row, text,
};
use ui_base::theme::Theme;
use ui_base::{Action, App, Reply, fade, json, radius, type_};
use ui_markdown::markdown::Markdown;

use crate::data::Issues;
use crate::uploads::{self, Upload};

/// Held to a byte budget, the least recently shown going first.
const BUDGET: usize = 32 * 1024 * 1024;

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
    data: Arc<[u8]>,
    /// `None` for what is no picture.
    picture: Option<Image>,
}

struct Cached {
    generation: u64,
    asset: Option<Arc<Asset>>,
    /// The length of its `data:` address, which is what React weighs.
    size: usize,
    used: u64,
}

#[derive(Default)]
pub struct Assets {
    cache: HashMap<String, Cached>,
    out: HashMap<String, u64>,
    /// How many cards on screen draw each address. One on screen is never dropped.
    shown: HashMap<String, usize>,
    clock: u64,
    images: Option<ImageCache>,
    /// The picture open over the window, and its name.
    open: Option<(String, String)>,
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

    fn land(&mut self, url: &str, asked: u64, now: u64, answer: Option<(Asset, usize)>) {
        if self.out.get(url) == Some(&asked) {
            self.out.remove(url);
        }
        if asked != now {
            return;
        }
        self.clock += 1;
        let (asset, size) = answer.map_or((None, 0), |(a, size)| (Some(Arc::new(a)), size));
        let cached = Cached {
            generation: asked,
            asset,
            size: size + 1,
            used: self.clock,
        };
        self.cache.insert(url.into(), cached);
        self.trim();
    }

    fn trim(&mut self) {
        let mut total: usize = self.cache.values().map(|c| c.size).sum();
        while total > BUDGET {
            let idle = self.cache.iter().filter(|(url, _)| !self.shown.contains_key(*url));
            let Some(oldest) = idle.min_by_key(|(_, c)| c.used).map(|(url, _)| url.clone()) else {
                return;
            };
            total -= self.cache.remove(&oldest).map_or(0, |c| c.size);
        }
    }

    /// What is held for `url`, and whether a newer answer is still awaited.
    /// The last one stays on a card while it is.
    fn at(&self, url: &str, generation: u64) -> (Option<Arc<Asset>>, bool) {
        let held = self.cache.get(url);
        let loading = held.is_none_or(|c| c.generation != generation);
        (held.and_then(|c| c.asset.clone()), loading)
    }

    fn images(&mut self, app: Option<ui_base::rune::AppHandle<App>>) -> &ImageCache {
        self.images.get_or_insert_with(|| {
            ImageCache::new(Arc::new(move || {
                if let Some(app) = &app {
                    app.wake();
                }
            }))
        })
    }
}

fn generation(app: &App) -> u64 {
    app.part::<Issues>().map_or(0, Issues::generation)
}

/// Decodes an answer. `None` for a refusal, or what is not base64.
fn decode(app: &mut App, reply: Reply) -> Option<(Asset, usize)> {
    let wire: Wire = serde_json::from_value(reply.ok()?).ok()?;
    let coded = wire.data_url.split_once(";base64,")?.1;
    let data: Arc<[u8]> = base64::engine::general_purpose::STANDARD.decode(coded).ok()?.into();
    let handle = app.handle();
    let still = handle.is_none();
    let images = app.part_mut::<Assets>().images(handle);
    let picture = wire
        .mime
        .starts_with("image/")
        .then(|| images.load_mime(data.clone(), &wire.mime, 1024.0, 1.0));
    // A snapshot takes one frame, so it waits for the picture to be in it.
    if let Some(picture) = picture.as_ref().filter(|_| still) {
        let _ = picture.wait();
    }
    let asset = Asset {
        bytes: wire.bytes,
        data,
        picture,
    };
    Some((asset, wire.data_url.len()))
}

fn load(app: &mut App, url: String) {
    let asked = generation(app);
    if !app.part_mut::<Assets>().begin(&url, asked) {
        return;
    }
    app.call("fetch_issue_asset", json!({ "url": url }), move |app, reply, _| {
        let answer = decode(app, reply);
        let now = generation(app);
        app.part_mut::<Assets>().land(&url, asked, now, answer);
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
    let look = app.look();
    let (source, found) = uploads::rewrite(source);
    let doc = Markdown::new(source)
        .key(key)
        .selectable(true)
        .on_link_tx(|app: &mut App, url, tx| app.act(Action::OpenUrl(url.into()), tx));
    // An issue's own link renderer leaves off the look a link has elsewhere.
    let style = ui_markdown::style(look)
        .paragraph_margin(0.0, 16.0)
        .image_margin(16.0, 4.0)
        .link(look.c.foreground)
        .link_underline(fade(look.c.foreground, 0.0));
    if found.is_empty() {
        return doc.render(&style);
    }
    let drawn: Vec<_> = found
        .iter()
        .enumerate()
        .map(|(n, upload)| RefCell::new(Some(draw(app, &format!("{key}/upload/{n}"), upload))))
        .collect();
    // The markdown gives way only to an image that is ready, so each stands on a dot.
    let dot = ImageCache::new(Arc::new(|| {})).rgba(1, 1, vec![0; 4]);
    doc.images(move |src| uploads::index_of(src).map(|_| dot.clone()))
        .image_frame(move |plain, frame| {
            uploads::index_of(frame.src)
                .and_then(|n| drawn.get(n)?.take())
                .unwrap_or(plain)
        })
        .render(&style)
}

fn draw(app: &App, key: &str, upload: &Upload) -> El {
    let look = app.look();
    let now = generation(app);
    let (asset, loading) = app
        .part::<Assets>()
        .map_or((None, true), |assets| assets.at(&upload.url, now));
    let picture = asset.as_ref().and_then(|a| a.picture.clone());
    let decoding = picture.as_ref().is_some_and(|p| !p.is_ready() && p.error().is_none());
    let shown = if upload.picture && (loading || decoding) {
        el().w_full()
            .h(96.0)
            .radius(radius::LG)
            .fill(fade(look.c.muted, 0.5))
            .looping(LoopSpec::opacity(2.0, 0.0, 0.5, 1.0))
    } else if let Some(picture) = picture.filter(|p| upload.picture && p.error().is_none()) {
        image(look, upload, &picture)
    } else {
        let name = match upload.name.as_str() {
            "" => "Image",
            name => name,
        };
        // In a paragraph, whose margin below is a paragraph's and not a picture's.
        col().w_full().mb(12.0).child(file(look, name, asset, loading))
    };
    let (url, seen, gone) = (upload.url.clone(), upload.url.clone(), upload.url.clone());
    let read = el()
        .key(format!("{key}/{now}"))
        .size(0.0, 0.0)
        .on_mount(move |app: &mut App, _: &mut Tx| load(app, url.clone()));
    col()
        .key(key)
        .w_full()
        .on_mount(move |app: &mut App, _: &mut Tx| {
            *app.part_mut::<Assets>().shown.entry(seen.clone()).or_default() += 1;
        })
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            let assets = app.part_mut::<Assets>();
            if let Some(n) = assets.shown.get_mut(&gone) {
                *n -= 1;
                if *n == 0 {
                    assets.shown.remove(&gone);
                }
            }
        })
        .child(shown)
        .child(read)
}

/// The picture at its own size, up to the pane's width. A press opens it.
fn image(look: &Theme, upload: &Upload, picture: &Image) -> El {
    let [w, _] = picture.intrinsic_size().unwrap_or([1.0, 1.0]);
    let name = if upload.name.is_empty() { "Image" } else { &upload.name };
    let open = (upload.url.clone(), name.to_string());
    let shown = el()
        .key("picture")
        .role("button")
        .label(name)
        .w_full()
        .max_w(w + 2.0)
        .px(1.0)
        .py(1.0)
        .radius(radius::LG)
        .border(1.0, look.c.border)
        .cursor(Cursor::ZoomIn)
        .child(el().w_full().pixels(picture.pixels()).radius(radius::LG - 1.0))
        .on_press(move |app: &mut App, _: &mut Tx| app.part_mut::<Assets>().open = Some(open.clone()));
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
    let (name, data) = (name.to_string(), asset.data.clone());
    let card = card
        .hover_group()
        .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
        .cursor(Cursor::Pointer)
        .child(
            icon(&lucide::DOWNLOAD, 16.0)
                .color(c.muted_foreground)
                .group_opacity(0.0, 1.0),
        )
        .on_press(move |_: &mut App, tx: &mut Tx| save(&name, data.clone(), tx));
    focus_ring(look, card)
}

/// Asks where, since there is no webview here to put it in Downloads.
fn save(name: &str, data: Arc<[u8]>, tx: &mut Tx) {
    let options = FileDialogOptions {
        file_name: Some(name.replace(['/', '\\'], "_")),
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |app: &mut App, picked, tx| {
        let written = match picked {
            Ok(Some(path)) => std::fs::write(path, &data).map_err(|e| e.to_string()),
            Ok(None) => Ok(()),
            Err(e) => Err(format!("{e:?}")),
        };
        if let Err(e) = written {
            app.act(Action::Notice(format!("Could not save the file. {e}")), tx);
        }
    });
}

/// The picture opened from a description, over the whole window
/// (`ImageLightbox.tsx`, for its one picture). The arrows and the strip of a set
/// are the `media` part's.
pub fn lightbox(app: &App) {
    let Some(assets) = app.part::<Assets>() else { return };
    let Some((url, name)) = &assets.open else { return };
    let Some(picture) = assets.at(url, 0).0.and_then(|a| a.picture.clone()) else {
        return;
    };
    let look = app.look();
    let (width, height) = app.window.get().size;
    // 40px round the window, and four fifths of what is left.
    let room = [(width - 80.0) * 0.8, (height - 80.0) * 0.8];
    let [w, h] = picture.intrinsic_size().unwrap_or([1.0, 1.0]);
    let fit = (room[0] / w).min(room[1] / h).clamp(0.0, 1.0);
    let shown = el()
        .size(w * fit, h * fit)
        .radius(radius::LG)
        .pixels(picture.pixels())
        .role("image")
        .label(name);
    let close = |app: &mut App, _: &mut Tx| app.part_mut::<Assets>().open = None;
    let button = Button::new("issue-picture/close")
        .name("Close")
        .icon(&lucide::X)
        .variant(Variant::Secondary)
        .size(Size::IconSm)
        .build(look)
        .on_press(close);
    let corner = row()
        .pin(None, Some(16.0), Some(16.0), None)
        .items_center()
        .gap(8.0)
        .child(kbd(look, "Esc"))
        .child(button);
    let backdrop = el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden().on_press(close);
    // Under the picture, or a press on it would reach the backdrop and close.
    let shown = shown.on_press(|_: &mut App, _: &mut Tx| {}).role("image");
    app.float(|layer| {
        headless::Dialog::new("issue-picture")
            .open(true)
            .role("dialog")
            .label(name.clone())
            .scrim(el().fill(Color::BLACK.alpha(0.8)).transition(Transition::opacity()))
            .layer_box(col().center())
            .content(
                col()
                    .size(width, height)
                    .center()
                    .child(backdrop)
                    .child(shown)
                    .child(corner)
                    .transition(Transition::scale(0.95)),
            )
            .on_close_tx(close)
            .build(layer);
    });
}

/// Opens an upload as pressing it does. For snapshots.
pub fn open(app: &mut App, url: &str, name: &str) {
    app.part_mut::<Assets>().open = Some((url.into(), name.into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://uploads.linear.app/1.png";

    fn asset(size: usize) -> Option<(Asset, usize)> {
        let asset = Asset {
            bytes: 1,
            data: Arc::new([1]),
            picture: None,
        };
        Some((asset, size))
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

        assets.land(URL, 1, 1, asset(1));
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
        assets.shown.insert("a".into(), 1);
        for url in ["a", "b", "c", "d"] {
            assets.begin(url, 0);
            assets.land(url, 0, 0, asset(BUDGET / 3));
        }
        let mut held: Vec<_> = assets.cache.keys().map(String::as_str).collect();
        held.sort_unstable();
        assert_eq!(held, ["a", "d"]);
    }

    #[test]
    fn a_size_reads_as_the_other_lists_say_it() {
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1_000), "1 KB");
        assert_eq!(format_bytes(48_200), "48.2 KB");
        assert_eq!(format_bytes(2_000_000), "2 MB");
    }
}
