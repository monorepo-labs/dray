//! `TailscaleSetup.tsx`: what Tailscale still wants on a server, the guide,
//! and the outlined choice that turns Remote on over it.

use std::mem::discriminant;

use rune::{Color, Cursor, El, Tx, col, el, row, text};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{Button, Dialog, Layer, Look, Size, Variant, focus_ring, spinner};
use ui_base::{Action, App, Reply, ServerAsk, Value, error_text, fade, json, radius, type_};
use ui_settings_rows::{command_chip, prompts};

use crate::copied::{copy, copy_icon};
use crate::tailscale::{Does, GUIDE, Way, need_line, way};
use crate::wire::Need;
use crate::{State, state};

/// This machine's own server, as React's `LOCAL` names it.
const LOCAL: &str = "local";

/// A press of a need's button, while it is the need on screen.
pub struct Press {
    need: Need,
    /// Which press this is, so an answer finds its own.
    run: u64,
    busy: bool,
    error: Option<String>,
}

impl Press {
    /// One as it stands, for a scene.
    pub fn new(need: &Value, busy: bool, error: Option<&str>) -> Option<Press> {
        Some(Press {
            need: read(need)?,
            run: 0,
            busy,
            error: error.map(str::to_string),
        })
    }
}

#[cfg(test)]
impl Press {
    pub fn failed(&self) -> bool {
        !self.busy && self.error.is_some()
    }
}

fn read(need: &Value) -> Option<Need> {
    serde::Deserialize::deserialize(need).ok()
}

/// Asks one server. More than this machine's is `machines`' to reach: until it
/// is in, a call meant for another must not land here.
fn on_server(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if server == LOCAL {
        app.call(cmd, args, land);
    } else {
        let why = format!("{server} can't be reached from here yet");
        land(app, Err(why.into()), &mut Tx::default());
    }
}

fn fix(app: &mut App, server: String, need: Need) {
    let state = app.part_mut::<State>();
    state.runs += 1;
    let run = state.runs;
    let press = Press {
        need,
        run,
        busy: true,
        error: None,
    };
    state.presses.insert(server.clone(), press);
    let asked = server.clone();
    on_server(app, &server, "remote_access_fix", json!({}), move |app, reply, tx| {
        let said = match reply {
            Ok(page) => match page.as_str().filter(|p| !p.is_empty()) {
                Some(page) => {
                    let asked = asked.clone();
                    let opening = tx.open_url_then(page, move |app: &mut App, opened, _| {
                        if let Err(e) = opened {
                            answered(app, &asked, run, Some(e.to_string()));
                        }
                    });
                    opening.err().map(|e| e.to_string())
                }
                None => None,
            },
            Err(e) => Some(error_text(&e)),
        };
        answered(app, &asked, run, said);
    });
}

fn answered(app: &mut App, server: &str, run: u64, error: Option<String>) {
    let presses = &mut app.part_mut::<State>().presses;
    if let Some(press) = presses.get_mut(server).filter(|p| p.run == run) {
        press.busy = false;
        press.error = error;
    }
}

fn open_page(tx: &mut Tx, url: &str) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open a link: {e}");
    }
}

/// What Tailscale still wants on `server`: one line, the guide, and the button
/// that does it where Dray can, else a page or a command. The server looks
/// again every few seconds, so there is no Check again.
pub fn need(app: &App, server: &str, need: &Value) -> El {
    let look = app.look();
    let kind = need["kind"].as_str().unwrap_or_default().to_string();
    let Some(need) = read(need) else { return el() };
    let press = state(app)
        .and_then(|s| s.presses.get(server))
        .filter(|p| discriminant(&p.need) == discriminant(&need));
    let busy = press.is_some_and(|p| p.busy);
    let error = press.and_then(|p| p.error.clone());
    let line = match error {
        Some(error) => text(error).color(look.c.destructive).selectable(true),
        None => text(need_line(&need)).color(look.c.muted_foreground),
    };
    let key = format!("tailscale/{server}/{kind}");
    let mut command = None;
    let action = match way(&need) {
        Way::Button(label, does) => {
            let fixing = does == Does::Fix && busy;
            let label = match need {
                Need::Install { .. } if fixing => "Installing…",
                _ => label,
            };
            let mut button = Button::new(format!("{key}/act"))
                .label(label)
                .variant(Variant::Secondary)
                .size(Size::Sm)
                .disabled(fixing);
            if fixing {
                button = button.leading(spinner(14.0, look.var("--secondary-foreground")));
            }
            let (server, need) = (server.to_string(), need.clone());
            Some(
                button
                    .build(look)
                    .on_press(move |app: &mut App, tx: &mut Tx| match &does {
                        Does::Fix => fix(app, server.clone(), need.clone()),
                        Does::Open(url) => open_page(tx, url),
                    }),
            )
        }
        Way::Command(line) => {
            command = Some(command_chip(app, &format!("{key}/command"), &line));
            None
        }
        Way::Nothing => None,
    };
    let (gone, own) = (server.to_string(), key.clone());
    col()
        .key(key.clone())
        .gap(8.0)
        // Keyed by the need, so what was pressed on one is not remembered by the
        // next, nor by the same one once the reader is back on the page.
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            app.part_mut::<State>().presses.remove(&gone);
            close_guide(app, &own);
        })
        .child(
            row()
                .min_h(32.0)
                .items_center()
                .gap(8.0)
                .child(line.font(type_::XS).wrap().grow(1.0).shrink().min_w(0.0))
                .child(guide_button(app, &key))
                .children(action),
        )
        .children(command)
}

/// A small icon button with its name in a real tooltip. Outline glyphs both,
/// so the guide's and the prompt's sit as a pair inside the Tailscale choice.
fn icon_action(app: &App, key: String, label: &str, glyph: &'static rune::Icon) -> El {
    Button::new(key)
        .name(label)
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .build(app.look())
        .help(label)
}

/// The info button that opens the guide, wherever Tailscale is offered.
fn guide_button(app: &App, key: &str) -> El {
    let own = key.to_string();
    icon_action(app, format!("{key}/guide"), "Tailscale guide", &lucide::INFO)
        .on_press(move |app: &mut App| app.part_mut::<State>().guide = Some(own.clone()))
}

/// The guide is its opener's own, so it goes when that does.
fn close_guide(app: &mut App, opener: &str) {
    let guide = &mut app.part_mut::<State>().guide;
    if guide.as_deref() == Some(opener) {
        *guide = None;
    }
}

/// The Tailscale choice when turning Remote on: one outlined control whose body
/// picks it, with the guide and the agent prompt riding inside, since both are
/// about setting up the way being picked. Three buttons side by side, not
/// nested: a button inside a button is not one a keyboard reaches.
pub fn choice(app: &App, server: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let key = format!("tailscale/{server}/choice");
    let server = server.to_string();
    let pick = Button::new(format!("{key}/pick"))
        .label("Tailscale")
        .icon(&dray::TAILNET)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
        .h(26.0)
        .pl(9.0)
        .hover_fill(Color::TRANSPARENT)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.act(Action::Server(ServerAsk::PickTailscale(server.clone())), tx)
        });
    let copy_key = format!("{key}/prompt");
    let prompt = icon_action(app, copy_key.clone(), "Copy agent prompt", copy_icon(app, &copy_key))
        .on_press(move |_: &mut App, tx: &mut Tx| copy(tx, copy_key.clone(), prompts::TAILSCALE));
    let own = key.clone();
    row()
        .key(key.clone())
        .on_unmount(move |app: &mut App, _: &mut Tx| close_guide(app, &own))
        .h(28.0)
        .items_center()
        .pr(2.0)
        .radius(radius::MD)
        .border(1.0, if look.dark { c.input } else { c.border })
        .fill(if look.dark { fade(c.input, 0.3) } else { c.card })
        .child(pick)
        .child(guide_button(app, &key))
        .child(prompt)
}

/// A muted ink that takes the page's on hover, as most quiet text here does.
pub fn quiet(look: &Look, e: El) -> El {
    e.color(look.c.muted_foreground).group_color(look.c.foreground)
}

/// The rule a link gets under the pointer, 2px under its baseline.
pub fn hover_rule(ink: Color) -> El {
    el().pin(Some(0.0), None, Some(0.0), Some(1.0))
        .h(1.0)
        .fill(fade(ink, 1.0))
        .group_opacity(0.0, 1.0)
        .a11y_hidden()
}

/// Quiet words that take the ink and a rule under the pointer.
fn words(app: &App, key: String, label: &str) -> El {
    let look = app.look();
    let e = row()
        .key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(quiet(look, text(label).font(type_::XS)))
        .child(hover_rule(look.c.foreground));
    focus_ring(look, e)
}

/// The page's own way to the guide, whatever Remote is doing.
pub fn note(app: &App) -> El {
    const NOTE: &str = "tailscale/note";
    words(app, NOTE.into(), "Tailscale setup guide")
        .on_unmount(|app: &mut App, _: &mut Tx| close_guide(app, NOTE))
        .on_press(|app: &mut App| app.part_mut::<State>().guide = Some(NOTE.into()))
}

/// Tailscale's setup as numbered steps, with each platform's download: the
/// server and every device that connects must share one tailnet. The prompt
/// is for a reader who would rather have their agent do it.
pub fn guide(app: &App, layer: &mut Layer) {
    if !state(app).is_some_and(|s| s.guide.is_some()) {
        return;
    }
    let look = app.look();
    let ink = look.var("--popover-foreground");
    let steps = GUIDE.iter().enumerate().map(|(i, step)| {
        let number = row()
            .size(20.0, 20.0)
            .center()
            .radius(10.0)
            .fill(look.c.veil_raised)
            .child(text((i + 1).to_string()).font(type_::medium(type_::XS)).color(ink));
        let links = step.links.iter().map(|(label, url)| {
            words(app, format!("tailscale-guide/{i}/{label}"), label)
                .on_press(move |_: &mut App, tx: &mut Tx| open_page(tx, url))
        });
        let mut said = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(4.0)
            .child(text(step.text).font(type_::UI).color(ink).wrap());
        if !step.links.is_empty() {
            said = said.child(row().flex_wrap().gaps(4.0, 12.0).children(links));
        }
        row().items_start().gap(12.0).child(number).child(said)
    });
    let key = "tailscale-guide/prompt";
    let prompt = Button::new(key)
        .label("Copy agent prompt")
        .icon(copy_icon(app, key))
        .variant(Variant::Secondary)
        .size(Size::Sm)
        .build(look)
        .on_press(move |_: &mut App, tx: &mut Tx| copy(tx, key.into(), prompts::TAILSCALE));
    Dialog::new("tailscale-guide", "Set up Tailscale")
        .width(384.0)
        .child(col().gap(12.0).children(steps))
        .child(row().child(prompt))
        .build(look, layer, |app: &mut App, _| app.part_mut::<State>().guide = None);
}
