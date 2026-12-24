//! What to open when nothing is: the views a blank tab can become, the dev
//! servers this browser's sessions run, and the pages visited lately. While
//! Chromium is not on disk, its download stands where the page would.

use rune::{
    Anim, Color, Curve, Easing, El, Icon, Key, ScrollSpec, Side, Span, TextStyle, col, el, icon, rich, row, text,
};
use serde_json::json;
use ui_base::faces::{self, Avatar, Mood};
use ui_base::icons::{hero, lucide};
use ui_base::kit::{At, Button, Item, Menu, Size, Variant, spinner};
use ui_base::theme::Theme;
use ui_base::{Action, App, TerminalPlace, TurnSlot, View, fade, radius, type_};

use crate::address::{Visit, bare, host_of};
use crate::calls::{self, Owner, web};
use crate::chrome::tool_wash;
use crate::marks::{favicon, want_icons};
use crate::web::{Chromium, LocalServer, Pane, Web};

/// How many of the session's visited pages are listed.
const RECENT: usize = 8;

/// The page's column: centred, and scrolled from its top where it is too tall.
pub fn page(key: String, column: El) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().min_h_frac(1.0).padding(32.0).center().child(column))
}

pub fn start(app: &App, pane: &Pane) -> El {
    let session = &pane.session;
    let none = Web::default();
    let w = app.part::<Web>().unwrap_or(&none);
    let look = app.look();
    let column = col().w_full().max_w(384.0);
    let cards = turn_cards(app, session);
    if let Some(status) = w.chromium.as_ref().filter(|c| **c != Chromium::Ready) {
        return page(
            format!("chromium/{session}"),
            chromium(look, column.gap(12.0).children(cards), status, w.download),
        );
    }
    let owners = calls::owners(app, session);
    let recent: &[Visit] = w.recent.get(session).map_or(&[], Vec::as_slice);
    let recent = (!recent.is_empty()).then(|| {
        let heading = heading(look, "Recently visited".into());
        let rows = recent.iter().take(RECENT).map(|v| visited(app, look, pane, v));
        col().gap(2.0).child(heading).children(rows)
    });
    let hint = text("Search or enter a URL above, or open a link from the chat.")
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .wrap()
        .shrink();
    let column = column
        .gap(16.0)
        .children(cards)
        .children(groups(app, session, &owners))
        .children(recent)
        .child(row().px(8.0).child(hint))
        .child(watch(app, pane, &owners, "start"))
        .child(recall(session));
    page(format!("start/{session}"), column)
}

/// Reads the pages visited when the start page comes up.
fn recall(session: &str) -> El {
    let of = session.to_string();
    unseen("recall").on_mount(move |app: &mut App, _| {
        let at = of.clone();
        calls::read_history(app, &of, move |app, visits| {
            want_icons(app, visits.iter().take(RECENT).map(|v| v.favicon.as_str()));
            web(app).recent.insert(at, visits);
        });
    })
}

/// Reads the servers for as long as this is on screen and the window frontmost:
/// each read is a `ps` and two `lsof`s.
pub fn watch(app: &App, pane: &Pane, owners: &[Owner], what: &str) -> El {
    let focused = app.window.get().focused || app.handle().is_none();
    let ids: Vec<_> = owners.iter().map(|o| o.session.as_str()).collect();
    let key = format!("{what}/{}/{focused}/{}", pane.key(), ids.join(" "));
    let (start, stop, of) = (key.clone(), key.clone(), pane.clone());
    unseen(key)
        .on_mount(move |app: &mut App, _| {
            if focused {
                calls::poll(app, &start, &of);
            }
        })
        .on_unmount(move |app: &mut App, _| calls::stop_polling(app, &stop))
}

/// An element that is only there or not, and takes no room in its column's gaps.
pub fn unseen(key: impl Into<String>) -> El {
    el().key(key.into()).absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden()
}

/// `margin-left: auto` for what follows, in a row whose gap is `gap`.
pub fn push(gap: f32) -> El {
    el().grow(1.0).ml(-gap)
}

fn heading(look: &Theme, words: String) -> El {
    row()
        .px(8.0)
        .pb(4.0)
        .child(text(words).font(type_::UI).color(look.c.muted_foreground).truncate())
}

fn ui(words: impl Into<String>, ink: Color) -> El {
    text(words.into()).font(type_::UI).color(ink)
}

/// Chromium is fetched after install, and this is where the reader watches it land.
fn chromium(look: &Theme, column: El, status: &Chromium, room: f32) -> El {
    let bar = matches!(status, Chromium::Downloading { .. }).then(|| {
        let share = status.percent().min(100) as f32 / 100.0;
        let ease = Curve::tween(0.3, Easing::cubic(0.4, 0.0, 0.2, 1.0));
        row()
            .h(4.0)
            .radius(2.0)
            .clip_rounded(2.0)
            .fill(fade(look.c.foreground, 0.2))
            .on_layout(|app: &mut App, [_, _, width, _]: [f32; 4]| web(app).download = width)
            // Up only once its room is known, so it doesn't grow from nothing.
            .children((room > 0.0).then(|| el().h(4.0).animated_width(room * share, ease).fill(look.c.primary)))
    });
    let label = match status {
        Chromium::Failed { .. } => "Retry",
        _ => "Download Chromium",
    };
    let button = (!status.busy()).then(|| {
        row().child(
            Button::new("chromium/download")
                .label(label)
                .variant(Variant::Outline)
                .size(Size::Sm)
                .build(look)
                .on_press(|app: &mut App| app.send("chromium_download", json!({}))),
        )
    });
    column
        .child(ui(status.describe(), look.c.muted_foreground).wrap())
        .children(bar)
        .children(button)
}

/// Diff, Files and Terminal, for a new tab that wanted a view rather than a
/// page. Clicking one turns this tab into it, in the same slot of the row.
fn turn_cards(app: &App, session: &str) -> Option<El> {
    let slot = app.part::<TurnSlot>().filter(|s| s.session == session);
    let usual = [View::Changes, View::Files, View::Terminal];
    let views = match slot {
        Some(slot) => slot.views.clone(),
        None if app.store.session(session).is_some() => usual.to_vec(),
        None => Vec::new(),
    };
    let places = slot.map_or(&[][..], |s| &s.places);
    let cards: Vec<_> = usual
        .into_iter()
        .filter(|v| views.contains(v))
        .map(|view| card(app, session, view, places))
        .collect();
    (!cards.is_empty()).then(|| row().gap(8.0).items_stretch().children(cards))
}

/// The tab row's own marks, so a card and the tab it turns into match.
fn card(app: &App, session: &str, view: View, places: &[TerminalPlace]) -> El {
    let look = app.look();
    let (label, glyph, size): (_, &'static Icon, _) = match view {
        View::Changes => ("Diff", &hero::DOCUMENT_PLUS, 16.0),
        View::Files => ("Files", &FOLDER_FILLED, 14.0),
        _ => ("Terminal", &lucide::SQUARE_TERMINAL, 16.0),
    };
    let key = format!("turn/{session}/{label}");
    let of = session.to_string();
    let card = col()
        .key(key.clone())
        .role("button")
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .gap(6.0)
        .px(12.0)
        .py(10.0)
        .radius(radius::LG)
        .border(1.0, look.c.border)
        .border_layout()
        .hover_fill(fade(look.c.foreground, 0.05))
        // The marks differ in size; one box keeps the labels level.
        .child(
            row()
                .size(16.0, 16.0)
                .center()
                .child(icon(glyph, size).color(look.c.muted_foreground)),
        )
        .child(ui(label, look.c.foreground))
        .on_press(move |app: &mut App, tx: &mut rune::Tx| app.act(Action::TurnTab(of.clone(), view, None), tx));
    if view != View::Terminal || places.len() < 2 {
        return card;
    }
    where_menu(app, session, &key, places);
    let open = app.menu(&key).is_some();
    let at = key.clone();
    let chevron = Button::new(format!("{key}/where"))
        .name("Where")
        .icon(&lucide::CHEVRON_DOWN)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .menu_open(open)
        .build(look)
        .fill(fade(look.c.foreground, 0.1))
        .press_on_down()
        .on_press(move |app: &mut App| app.open_menu(&at, At::Key(at.clone(), Side::Bottom)));
    let corner = row().absolute(0.0, 8.0).w_full().pr(8.0).justify_end().child(chevron);
    card.child(corner).on_key(move |app: &mut App, pressed, _| {
        let down = pressed.key == Key::Down;
        if down {
            app.open_menu(&key, At::Key(key.clone(), Side::Bottom));
        }
        down
    })
}

/// Lucide's folder, filled in, as the project picker draws one.
static FOLDER_FILLED: Icon = Icon::svg(
    "lucide-folder-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"##,
);

/// Every place the Terminal card can open a shell: the row's own, its open
/// tasks', and the other machines'.
fn where_menu(app: &App, session: &str, key: &str, places: &[TerminalPlace]) {
    let Some(open) = app.menu(key) else { return };
    let look = app.look();
    let own = app.store.session(session);
    let bot = own.and_then(|o| app.store.bot_at(&o.cwd));
    let entries = places.iter().enumerate().map(|(i, place)| {
        let of = session.to_string();
        let turn = move |app: &mut App, tx: &mut rune::Tx| {
            app.act(Action::TurnTab(of.clone(), View::Terminal, Some(i)), tx);
        };
        let server = || {
            let glyph = icon(&lucide::SERVER, 14.0).color(look.c.muted_foreground);
            row().size(16.0, 16.0).center().child(glyph)
        };
        let item = match place {
            TerminalPlace::Own { machine } => match (bot, own) {
                (Some(bot), _) => {
                    let avatar = match &bot.avatar {
                        Some(a) => Avatar {
                            shape: a.shape.clone(),
                            hue: a.hue as f32,
                            colour: a.colour.clone(),
                        },
                        None => Avatar::seeded(&bot.id),
                    };
                    Item::new(bot.name.clone()).lead(faces::bot_face(look, &avatar, 16.0, Mood::Idle))
                }
                (None, Some(own)) => Item::new(own.title.clone()).lead(face(look, &own.session_id, 16.0, false)),
                (None, None) => Item::new(machine.clone()).lead(server()),
            },
            TerminalPlace::Task {
                session,
                title,
                working,
                machine,
            } => {
                let item = Item::new(title.clone()).lead(face(look, session, 16.0, *working));
                match machine {
                    Some(machine) => item.note(machine.clone()),
                    None => item,
                }
            }
            TerminalPlace::Machine { machine } => Item::new(machine.clone()).lead(server()),
        };
        item.max_label(128.0).on_select(turn).into()
    });
    let menu = Menu::new(key, open.at.clone(), entries.collect())
        .align_end()
        .auto_width()
        .min_width(160.0);
    app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
}

/// A task's face, drawn from its id.
pub fn face(look: &Theme, session: &str, size: f32, working: bool) -> El {
    let mood = if working { Mood::Working } else { Mood::Idle };
    faces::bot_face(look, &Avatar::seeded(session), size, mood)
}

fn visited(app: &App, look: &Theme, pane: &Pane, visit: &Visit) -> El {
    let title = match visit.title.as_str() {
        "" => host_of(&visit.url),
        title => title.into(),
    };
    let (of, url) = (pane.clone(), visit.url.clone());
    row()
        .key(format!("visit/{}", visit.url))
        .min_h(28.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::MD)
        .hover_fill(fade(look.c.foreground, 0.05))
        .child(favicon(app, &visit.favicon, false, look.c.foreground))
        .child(ui(title, look.c.foreground).truncate().min_w(0.0).shrink())
        .child(push(8.0))
        .child(
            text(bare(&visit.url))
                .font(type_::UI.mono())
                .color(look.c.muted_foreground)
                .truncate()
                .shrink_by(0.0)
                .max_w_frac(0.5),
        )
        .on_press(move |app: &mut App| calls::visit(app, &of, &url, true, None))
}

/// The running servers, a section per owner with any: the new tab's list, and
/// the one under a stopped server's page.
pub fn groups(app: &App, browser: &str, owners: &[Owner]) -> Vec<El> {
    let Some(w) = app.part::<Web>() else {
        return Vec::new();
    };
    let look = app.look();
    let lists = owners.iter().filter_map(|o| {
        let list = w.servers.get(&o.session).filter(|l| !l.is_empty())?;
        let cards = list.iter().map(|s| server(look, w, browser, o, s));
        let section = col().key(format!("servers/{}", o.session)).gap(6.0);
        Some(section.child(whose(app, look, w, o)).children(cards))
    });
    lists.collect()
}

/// A list's heading: where the browser's own session runs, or the task's face,
/// title and machine.
fn whose(app: &App, look: &Theme, w: &Web, owner: &Owner) -> El {
    let machine = w.machines.get(&owner.session).map(|m| m.name.clone());
    let Some(task) = app.store.session(&owner.session).filter(|_| owner.task) else {
        let words = machine.map_or("Running locally".into(), |m| format!("Running on {m}"));
        return heading(look, words);
    };
    let muted = look.c.muted_foreground;
    row()
        .px(8.0)
        .pb(4.0)
        .gap(6.0)
        .items_center()
        .child(face(look, &task.session_id, 16.0, false))
        .child(ui(task.title.clone(), look.c.foreground).truncate().min_w(0.0).shrink())
        .child(push(6.0))
        .children(machine.map(|m| {
            row()
                .pl(8.0)
                .gap(4.0)
                .items_center()
                .child(icon(&lucide::SERVER, 12.0).color(muted))
                .child(ui(m, muted))
        }))
}

/// Words that take a line under them while the pointer is on their row.
fn hot(words: &str, style: TextStyle, ink: Color, line: Option<Color>) -> El {
    let span = line.map(|line| Span::new(0, words.len()).underline(line));
    let words = rich(words.to_string(), Vec::from_iter(span));
    words.font(style).color(ink).nowrap()
}

/// Notes what is under the pointer, for what React does with `hover:` on text.
fn hovers(e: El, id: String) -> El {
    e.on_hover_change(move |app: &mut App, on, _| {
        let w = web(app);
        if on {
            w.over = Some(id.clone());
        } else if w.over.as_ref() == Some(&id) {
            w.over = None;
        }
    })
}

/// A bordered card per server, so a link under it reads as part of the same thing.
fn server(look: &Theme, w: &Web, browser: &str, owner: &Owner, s: &LocalServer) -> El {
    let c = &look.c;
    let key = format!("{}:{}", owner.session, s.port);
    let over = w.over.as_ref() == Some(&format!("server/{key}"));
    let line = |words: &str, style, ink| hot(words, style, ink, over.then_some(c.foreground));
    let (of, port, at) = (owner.session.clone(), s.port, browser.to_string());
    let mut open = row()
        .key(format!("server/{key}"))
        .role("button")
        .label(format!("localhost:{port}"))
        .grow(1.0)
        .min_w(0.0)
        .px(6.0)
        .py(4.0)
        .gap(8.0)
        .items_center()
        .child(line(&format!("localhost:{port}"), type_::UI.mono(), c.foreground))
        .child(
            line(&s.process, type_::UI, c.muted_foreground)
                .truncate()
                .min_w(0.0)
                .shrink(),
        );
    // A task's heading already says whose it is.
    if s.mine && !owner.task {
        open = open
            .child(push(8.0))
            .child(line("this session", type_::UI, c.muted_foreground));
    }
    let open = hovers(open, format!("server/{key}"))
        .on_press(move |app: &mut App, tx: &mut rune::Tx| calls::open_server(app, &of, port, &at, tx));
    let top = row()
        .min_h(36.0)
        .padding(4.0)
        .gap(4.0)
        .items_center()
        .child(open)
        .children(s.share.is_none().then(|| share(look, w, browser, owner, port)));
    col()
        .key(format!("card/{key}"))
        .radius(radius::LG)
        .border(1.0, c.border)
        .border_layout()
        .child(top)
        .children(s.share.as_ref().map(|url| shared(look, w, browser, owner, port, url)))
}

/// An icon that slides its name out under the pointer, and keeps it out while
/// the link is being made.
fn share(look: &Theme, w: &Web, browser: &str, owner: &Owner, port: u16) -> El {
    let key = format!("{}:{port}", owner.session);
    let id = format!("share/{key}");
    let busy = w.sharing.get(browser);
    let making = busy.filter(|(at, _)| *at == key);
    let label = match making {
        None => "Get shareable link",
        Some((_, true)) => "Getting a certificate…",
        Some(_) => "Creating link…",
    };
    let out = making.is_some() || busy.is_none() && w.over.as_ref() == Some(&id);
    let width = w.labels.get(label).copied().unwrap_or_default();
    // React slides a max-width of 160 over 200ms, which has passed the label's
    // own width in the first third on the way out.
    let ease = Easing::cubic(0.0, 0.0, 0.2, 1.0);
    let slide: Anim = Curve::tween(if out { 0.06 } else { 0.2 }, ease).into();
    let ink = look.c.muted_foreground;
    let style = type_::medium(type_::UI);
    let words = row()
        .pr(2.0)
        .pl(6.0)
        .on_layout(move |app: &mut App, [_, _, width, _]: [f32; 4]| {
            web(app).labels.insert(label, width);
        })
        .child(
            text(label)
                .font(style)
                .color(ink)
                .group_color(look.c.foreground)
                .nowrap(),
        );
    let mark = match making {
        Some(_) => spinner(14.0, ink),
        None => icon(&lucide::SHARE2, 14.0).color(ink).group_color(look.c.foreground),
    };
    let button = Button::new(id.clone())
        .name("Get shareable link")
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .disabled(busy.is_some())
        .build(look)
        .px(7.0)
        .gap(0.0)
        .hover_fill(tool_wash(look))
        .child(mark)
        .child(
            row()
                .key("label")
                .clip_x()
                .animated_width(if out { width } else { 0.0 }, slide)
                .opacity(if out { 1.0 } else { 0.0 })
                .opacity_motion(Curve::tween(0.2, ease))
                .child(words),
        );
    let (of, at) = (owner.session.clone(), browser.to_string());
    hovers(button, id).on_press(move |app: &mut App| calls::share(app, &of, port, &at))
}

/// A dev server's public link, the lower half of its server's card. The address
/// opens in this browser, ⌘-click in the system's.
fn shared(look: &Theme, w: &Web, browser: &str, owner: &Owner, port: u16, url: &str) -> El {
    let c = &look.c;
    let id = format!("shared/{}:{port}", owner.session);
    let copied = w.copied.as_deref() == Some(url);
    let small = |name: &str, tip: &str, glyph: &'static Icon| {
        Button::new(format!("{id}/{name}"))
            .name(name)
            .icon(glyph)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .build(look)
            .help(tip)
    };
    let over = w.over.as_ref() == Some(&id);
    let line = over.then_some(c.foreground);
    let host = hot(&host_of(url), type_::UI.mono(), c.foreground, line).truncate();
    let (open, copy) = (url.to_string(), url.to_string());
    let pane = Pane {
        session: browser.into(),
        tab: None,
    };
    let (of, at) = (owner.session.clone(), browser.to_string());
    let link = row()
        .key(format!("{id}/open"))
        .role("button")
        .label(host_of(url))
        .grow(1.0)
        .min_w(0.0)
        .child(host.min_w(0.0).shrink())
        .help(url)
        .help_delay(0.7);
    row()
        .key(id.clone())
        .padding(4.0)
        .pl(10.0)
        .gap(6.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .border_layout()
        .child(icon(&lucide::GLOBE, 14.0).color(c.muted_foreground))
        .child(
            hovers(link, id.clone()).on_press(move |app: &mut App, tx: &mut rune::Tx| {
                if tx.mods().logo {
                    return calls::outside(tx, &open);
                }
                calls::visit(app, &pane, &open, true, None);
            }),
        )
        .child(
            small(
                "Copy link",
                if copied { "Copied" } else { "Copy link" },
                if copied { &lucide::CHECK } else { &lucide::COPY },
            )
            .on_press(move |app: &mut App, tx: &mut rune::Tx| calls::copy(app, &copy, tx)),
        )
        .child(
            small("Stop sharing", "Stop sharing", &lucide::X)
                .on_press(move |app: &mut App| calls::unshare(app, &of, port, &at)),
        )
}
