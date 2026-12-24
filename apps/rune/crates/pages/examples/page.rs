//! A window with one page in it, to look at the engine by hand:
//! `cargo run -p ui-pages --example page -- https://example.com`. See `engine/README.md`.
//!
//! What the page doesn't take is named on top, as the app would get it.

use rune::{AppSpec, Color, Cx, El, KeyEvent, Tx, Waker, col, el, row, text};
use ui_pages::{Event, Pages, SHARED_PROFILE, describe_chromium, goes_to_app, profile_folder};

struct Window {
    pages: Pages,
    tabs: Vec<u64>,
    shown: usize,
    scale: f32,
    said: String,
}

fn init() -> Window {
    let root = std::env::var_os("HOME")
        .map_or_else(std::env::temp_dir, Into::into)
        .join(".dray-rune/browser");
    let (tabs, said) = (Vec::new(), String::new());
    Window {
        pages: Pages::new(&root),
        tabs,
        shown: 0,
        scale: 1.0,
        said,
    }
}

fn setup(w: &mut Window, waker: Waker) {
    w.pages.set_waker(waker);
    w.pages.download();
}

fn show(w: &mut Window, at: usize) {
    w.shown = at.min(w.tabs.len().saturating_sub(1));
    let on_screen: Vec<u64> = w.tabs.get(w.shown).copied().into_iter().collect();
    w.pages.show(&on_screen);
}

fn poll(w: &mut Window, _: f64, tx: &mut Tx) -> bool {
    w.scale = tx.scale();
    for event in w.pages.poll() {
        match event {
            Event::Opened { tab, background, .. } => {
                w.tabs.push(tab);
                if !background {
                    show(w, w.tabs.len() - 1);
                }
            }
            Event::Closed { tab } => {
                w.tabs.retain(|t| *t != tab);
                show(w, w.shown);
            }
            Event::Answered { .. } => {}
        }
    }
    if w.tabs.is_empty() {
        let url = std::env::args().nth(1).unwrap_or_else(|| "https://example.com".into());
        match w.pages.open(&profile_folder(SHARED_PROFILE, false), &url) {
            Ok(tab) => {
                w.said.clear();
                w.tabs.push(tab);
                show(w, 0);
            }
            Err(why) => w.said = why,
        }
    }
    true
}

fn view(w: &Window, _: &mut Cx<Window>) -> El {
    let strip = w.tabs.iter().enumerate().map(|(at, id)| {
        let title = w.pages.tab(*id).map(|t| t.title.clone()).unwrap_or_default();
        let ink = if at == w.shown {
            Color::WHITE
        } else {
            Color { a: 0.5, ..Color::WHITE }
        };
        el().key(format!("tab-{id}"))
            .on_press(move |w: &mut Window, _: &mut Tx| show(w, at))
            .child(text(title).color(ink))
    });
    let page = match w.tabs.get(w.shown) {
        Some(&tab) => w.pages.view(
            "page",
            tab,
            w.scale,
            1.0,
            |w: &mut Window| &mut w.pages,
            |w| w.pages.host_mut(),
            |_, _| {},
        ),
        None => el().child(text(describe_chromium(w.pages.chromium())).color(Color::WHITE)),
    };
    col()
        .key("window")
        .fill(Color::BLACK)
        .w_full()
        .h_full()
        .on_key(|w: &mut Window, ev: &KeyEvent, _: &mut Tx| {
            w.said = format!("the app gets {:?}", ev.key);
            goes_to_app(ev)
        })
        .child(
            row()
                .key("strip")
                .h(32.0)
                .px(10.0)
                .gap(16.0)
                .items_center()
                .children(strip)
                .child(
                    text(w.pages.trouble().unwrap_or_else(|| w.said.clone())).color(Color { b: 0.2, ..Color::WHITE }),
                ),
        )
        .child(el().key("page-box").grow(1.0).w_full().child(page))
}

fn main() {
    env_logger::init();
    let mut app = AppSpec::new("Dray pages", (1000.0, 700.0), init, view);
    app.setup = Some(setup);
    app.poll = Some(poll);
    rune::run(app);
}
