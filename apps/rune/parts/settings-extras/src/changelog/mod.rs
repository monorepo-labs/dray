//! Every release, newest first, as drayhq.com/changelog draws it. The beta
//! channel sees betas too.

pub mod feed;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use feed::{Item, Kind, Media, Release, Run, date, for_channel, runs};
use rune::text::SpanBox;
use rune::{El, Image, ImageCache, Link, Span, SurfaceFit, TextDecoration, Tx, col, el, icon, memo, rich, row, text};
use ui_base::kit::{Button, Look, Size, Variant, spinner};
use ui_base::{App, CHANGELOG_PLAYER, Place, Shown, dray_core, fade, icons::hero, radius, type_};
use ui_settings_rows::{Section, card};

use crate::open_out;
use crate::rows::body;

/// `www`, as React asks: the apex answers with a redirect.
const FEED: &str = "https://www.drayhq.com/changelog.json";
/// How long the feed and one picture may take. The client itself waits for ever.
const FEED_WAIT: Duration = Duration::from_secs(20);
const PICTURE_WAIT: Duration = Duration::from_secs(60);
/// The widest a picture is drawn: Settings' 576px column, less the card's
/// padding, the dot beside the item and the border.
const PICTURE: f32 = 576.0 - 32.0 - 15.0 - 2.0;

/// Read once a run. A failure is forgotten, so the next visit asks again.
#[derive(Default)]
pub struct Changelog {
    pub releases: Option<Vec<Release>>,
    pub failed: bool,
    asking: bool,
    cache: Option<ImageCache>,
    pictures: HashMap<String, Option<Image>>,
    /// Those that never came, until the page is left.
    lost: HashSet<String>,
}

/// Reads the feed, unless it is here or on its way.
pub fn load(app: &mut App) {
    let Some(handle) = app.handle() else { return };
    let my = app.part_mut::<Changelog>();
    my.failed = false;
    if my.releases.is_some() || std::mem::replace(&mut my.asking, true) {
        return;
    }
    fetch(FEED.into(), FEED_WAIT, move |answer| {
        let read = answer.and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()));
        handle.update(move |app, _| {
            let my = app.part_mut::<Changelog>();
            my.asking = false;
            match read {
                Ok(releases) => my.releases = Some(releases),
                Err(e) => {
                    log::warn!("changelog: {e}");
                    my.failed = true;
                }
            }
        });
    });
}

/// The page left: its pictures go, and are read again on the next visit.
pub fn leave(app: &mut App) {
    let my = app.part_mut::<Changelog>();
    my.pictures.clear();
    my.lost.clear();
}

/// A picture reached the screen: fetches it, the first time.
fn show_picture(app: &mut App, url: &str) {
    let Some(handle) = app.handle() else { return };
    let my = app.part_mut::<Changelog>();
    if my.pictures.contains_key(url) {
        return;
    }
    my.pictures.insert(url.into(), None);
    let url = url.to_string();
    fetch(url.clone(), PICTURE_WAIT, move |answer| {
        handle.update(move |app, _| match answer {
            // Not where the page has left since.
            Ok(bytes) if app.part_mut::<Changelog>().pictures.contains_key(&url) => add_picture(app, &url, bytes),
            Ok(_) => {}
            Err(e) => {
                log::warn!("{url}: {e}");
                let my = app.part_mut::<Changelog>();
                if my.pictures.contains_key(&url) {
                    my.lost.insert(url);
                }
            }
        });
    });
}

/// Puts a picture's file in, to be drawn once it is decoded, no larger than it is drawn.
pub fn add_picture(app: &mut App, url: &str, bytes: Vec<u8>) {
    let (handle, scale) = (app.handle(), app.window.get().scale.max(1.0));
    let my = app.part_mut::<Changelog>();
    let cache = my.cache.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|_, _| {});
            }
        }))
    });
    let picture = cache.load_resized(bytes, [PICTURE, PICTURE * 8.0], scale, SurfaceFit::Fit);
    my.pictures.insert(url.into(), Some(picture));
}

fn fetch(url: String, wait: Duration, done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
    std::thread::spawn(move || {
        let read = async {
            let reply = dray_core::http()
                .get(&url)
                .timeout(wait)
                .send()
                .await?
                .error_for_status()?;
            reply.bytes().await
        };
        let answer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(read).map_err(|e| e.to_string()));
        done(answer.map(|b| b.to_vec()));
    });
}

/// The tab's body.
pub fn draw(app: &App) -> El {
    let look = app.look();
    let blank = Changelog::default();
    let my = app.part::<Changelog>().unwrap_or(&blank);
    if my.failed {
        let again = Button::new("changelog/again")
            .label("Try again")
            .variant(Variant::Outline)
            .size(Size::Sm)
            .muted()
            .build(look)
            .on_press(|app: &mut App, _: &mut Tx| load(app));
        return row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                text("Couldn't load the changelog.")
                    .font(type_::UI)
                    .color(look.c.muted_foreground),
            )
            .child(again);
    }
    let Some(releases) = &my.releases else {
        return row().w_full().child(spinner(16.0, look.c.muted_foreground));
    };
    let beta = app.prefs.str("ade.updateChannel") == Some("beta");
    let shown = for_channel(releases, beta).filter(|r| !r.sections.is_empty());
    body(shown.map(|r| {
        // A player's own state is not in the key below.
        if media(r).any(|m| m.kind == "video") {
            return release(app, my, r);
        }
        let pictures: Vec<_> = media(r)
            .map(|m| (my.ready(&m.url).map(|p| p.size()), my.is_lost(&m.url)))
            .collect();
        memo(
            format!("changelog/{}", r.version),
            (look.version(), r, pictures),
            || release(app, my, r),
        )
    }))
}

fn media(r: &Release) -> impl Iterator<Item = &Media> {
    r.sections.iter().flat_map(|s| &s.items).flat_map(|i| &i.media)
}

impl Changelog {
    fn ready(&self, url: &str) -> Option<&Image> {
        self.pictures
            .get(url)?
            .as_ref()
            .filter(|p| p.is_ready() && p.error().is_none())
    }

    /// Whether it never came, or is no picture.
    fn is_lost(&self, url: &str) -> bool {
        let broken = |p: &Image| p.error().is_some();
        self.lost.contains(url) || self.pictures.get(url).and_then(Option::as_ref).is_some_and(broken)
    }
}

fn release(app: &App, my: &Changelog, r: &Release) -> El {
    let look = app.look();
    let c = &look.c;
    let version = text(r.version.as_str())
        .font(type_::medium(type_::UI))
        .color(c.foreground);
    let day = r
        .date
        .as_ref()
        .map(|d| text(date(d)).font(type_::UI).color(c.muted_foreground));
    let title = row().gap(8.0).role("heading").child(version).children(day);
    let kinds = r.sections.iter().map(|s| {
        let (label, glyph, ink) = match s.kind {
            Kind::New => ("New", &hero::SPARKLES, c.accent_add),
            Kind::Improved => ("Improved", &hero::ARROW_UP_CIRCLE, c.accent_mention),
            Kind::Fixed => ("Fixed", &hero::WRENCH, c.accent_issue),
        };
        let head = row()
            .gap(6.0)
            .items_center()
            .role("heading")
            .child(icon(glyph, 14.0).color(ink))
            .child(text(label).font(type_::medium(type_::UI)).color(ink));
        let items = s.items.iter().map(|i| item(app, my, i));
        col()
            .w_full()
            .gap(8.0)
            .child(head)
            .child(col().w_full().gap(12.0).role("list").children(items))
    });
    let all = col().w_full().padding(16.0).gap(20.0).children(kinds);
    Section::new(title).child(card(look, [all])).build(look)
}

/// `leading-relaxed` on the interface's 13px.
const LINE: rune::TextStyle = rune::TextStyle {
    line_height: type_::line(13.0 * 1.625),
    ..type_::UI
};

fn item(app: &App, my: &Changelog, i: &Item) -> El {
    let look = app.look();
    let c = &look.c;
    // Hung on the first line's own height, so it stays with that line where the text wraps.
    let dot = row()
        .h(LINE.line_height)
        .items_center()
        .child(el().size(5.0, 5.0).radius(2.5).fill(fade(c.muted_foreground, 0.6)));
    let title = i.title.as_deref().filter(|t| !t.is_empty());
    let title = title.map(|t| line(look, t, type_::medium(LINE)).color(c.foreground));
    let paragraphs = i.body.split("\n\n").filter(|p| !p.is_empty());
    let words = paragraphs.map(|p| line(look, p, LINE).color(c.muted_foreground));
    let media = i.media.iter().map(|m| match m.kind.as_str() {
        "video" => video(app, m),
        _ => picture(look, my, m),
    });
    row()
        .w_full()
        .gap(10.0)
        .items_start()
        .role("listitem")
        .child(dot)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .children(title)
                .children(words)
                .children(media),
        )
}

/// One paragraph with its marks. Its own line breaks fold into spaces, as HTML's do.
fn line(look: &Look, words: &str, font: rune::TextStyle) -> El {
    let c = &look.c;
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let (mut out, mut spans, mut code, mut links) = (String::new(), Vec::new(), Vec::new(), Vec::new());
    let mut lines = Vec::new();
    for run in runs(&words) {
        let at = out.len();
        match run {
            Run::Text(s) | Run::Code(s) | Run::Bold(s) => out += s,
            Run::Link { words, .. } => out += words,
        }
        let span = Span::new(at, out.len());
        match run {
            Run::Text(_) => {}
            Run::Code(_) => {
                spans.push(span.mono().size(font.size * 0.9));
                code.push(at..out.len());
            }
            Run::Bold(_) => spans.push(span.weight(500.0).color(c.foreground)),
            Run::Link { url, .. } => {
                spans.push(span.color(c.foreground));
                // `underline-offset-4`, from the baseline; Geist's own line sits a tenth of its size under it.
                let under = TextDecoration::underline(at..out.len()).color(c.foreground);
                lines.push(under.offset(4.0 - font.size * 0.1));
                links.push(Link::new(at..out.len(), url).href(url));
            }
        }
    }
    let mut e = rich(out, spans).font(font).text_decorations(lines).wrap();
    for range in code {
        e = e.span_box(range, SpanBox::new().bg(c.muted).pad_x(4.0, 4.0).radius(4.0));
    }
    if links.is_empty() {
        return e;
    }
    for link in links {
        e = e.link(link);
    }
    e.on_link(|_: &mut App, url: &str, tx: &mut Tx| open_out(url, tx))
}

/// A recording in the media part's player, which asks for it as it is drawn.
fn video(app: &App, m: &Media) -> El {
    let shown = Shown {
        src: m.url.clone(),
        name: m.alt.clone(),
        video: true,
    };
    let player = app.draw(Place::Player(CHANGELOG_PLAYER, &[shown], 0));
    col().w_full().children(player)
}

/// A picture, fetched as it nears the screen. Until then it is its border alone.
fn picture(look: &Look, my: &Changelog, m: &Media) -> El {
    let frame = col()
        .key(m.url.as_str())
        .w_full()
        .mt(4.0)
        .padding(1.0)
        .radius(radius::LG)
        .border(1.0, look.c.border)
        .role("img")
        .label(m.alt.as_str());
    match my.ready(&m.url).and_then(|p| p.size().map(|size| (p, size))) {
        Some((p, [w, h])) => frame.child(
            el().w_full()
                .aspect_ratio(w as f32 / h as f32)
                .radius(radius::LG - 1.0)
                .clip_rounded(radius::LG - 1.0)
                .pixels_fit(p.pixels(), SurfaceFit::Fit),
        ),
        None if my.is_lost(&m.url) => frame.child(text(m.alt.clone()).font(LINE).color(look.c.muted_foreground).wrap()),
        None => {
            let url = m.url.clone();
            frame.h(2.0).on_visible(move |app: &mut App, on: bool, _: &mut Tx| {
                if on {
                    show_picture(app, &url);
                }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_kept_as_drawn_and_goes_with_the_page() {
        let mut app = App::bare();
        let file = include_bytes!("../../fixtures/picture.png");
        let [own, _] = ImageCache::new(Arc::new(|| {})).load(&file[..]).wait().unwrap();
        assert!(own as f32 > PICTURE, "the fixture is larger than it is drawn");
        add_picture(&mut app, "a", file.to_vec());
        let picture = app.part::<Changelog>().unwrap().pictures["a"].clone().unwrap();
        assert_eq!(picture.wait().unwrap()[0], PICTURE as u32);
        leave(&mut app);
        assert!(app.part::<Changelog>().unwrap().pictures.is_empty());
    }

    const URL: &str = "https://example.com/picture.png";

    /// Whether the picture's words are on the page, once `lose` has run on a page already drawn.
    fn says_its_words(lose: impl FnOnce(&mut App)) -> bool {
        let mut app = App::bare();
        let feed = include_str!("../../fixtures/changelog.json");
        app.part_mut::<Changelog>().releases = serde_json::from_str(feed).unwrap();
        app.stage((640.0, 1200.0), draw);
        let mut rt = ui_base::snapshot::runtime(app, (640.0, 1200.0));
        let said = |rt: &rune::Runtime<App>| rt.elements().iter().any(|e| e.text.as_deref() == Some("A picture"));
        rt.frame(0.0);
        assert!(!said(&rt));
        rt.update(|app, _| lose(app));
        rt.frame(0.1);
        said(&rt)
    }

    #[test]
    fn a_picture_that_never_came_or_is_none_says_its_words() {
        assert!(says_its_words(|app| {
            app.part_mut::<Changelog>().lost.insert(URL.into());
        }));
        assert!(says_its_words(|app| {
            add_picture(app, URL, b"<html>".to_vec());
            let picture = app.part::<Changelog>().unwrap().pictures[URL].clone().unwrap();
            assert!(picture.wait().is_err());
        }));
    }
}
