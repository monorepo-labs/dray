//! The face, its name typed under it, and names to Tab through (`NameStep`).

use rune::{Align, Color, El, Key, TextStyle, Tx, col, el, row, text, text_input};
use ui_base::faces::Avatar;
use ui_base::store::LOCAL;
use ui_base::{App, error_text, json};

use crate::flow::{self, Bot, Step};
use crate::page::{COLOURS, FADE, body, button, face, failure, headline, hint, hints, line, rise, step, white};

/// The names offered under the field, in this order.
const NAMES: [&str; 4] = ["Max", "Sky", "Developer", "CTO"];
/// The field.
pub const FIELD: &str = "first-run/name";

fn set(app: &mut App, name: &str) {
    let flow = flow::flow(app);
    flow.name.replace_text(name);
    flow.name_error = None;
}

/// The name after the one typed, the first after any that is not on offer.
fn next(app: &mut App, _: &mut Tx) {
    let typed = &flow::flow(app).name.text;
    let at = NAMES.iter().position(|n| n == typed).map_or(0, |i| i + 1);
    set(app, NAMES[at % NAMES.len()]);
}

/// Saves the bot as it has been made, where that changed it, and goes on.
fn done(app: &mut App, _: &mut Tx) {
    let run = flow::flow(app).run;
    let flow = flow::flow(app);
    let name = flow.name.text.trim().to_string();
    if name.is_empty() {
        return;
    }
    let changed = |b: &&Bot| b.name != name || b.avatar.as_ref() != Some(&flow.avatar);
    let Some(bot) = flow.bot.as_ref().filter(changed) else {
        return go_on(app);
    };
    let Avatar { shape, hue, colour } = &flow.avatar;
    let mut avatar = json!({ "shape": shape, "hue": hue });
    if let Some(colour) = colour {
        avatar["colour"] = json!(colour);
    }
    let args = json!({ "id": bot.id, "name": name, "avatar": avatar, "permissionMode": null });
    app.call_to(Some(LOCAL), "edit_bot", args, move |app, reply, _| {
        let Some(flow) = flow::still(app, run).filter(|f| f.step == Step::Name) else {
            return;
        };
        match reply {
            Ok(bot) => {
                flow.bot = Bot::read(&bot).or(flow.bot.take());
                go_on(app);
            }
            Err(e) => flow.name_error = Some(error_text(&e)),
        }
    });
}

fn go_on(app: &mut App) {
    flow::flow(app).name_error = None;
    let ready = flow::ready(app);
    if ready.len() > 1 {
        return flow::go(app, Step::Harness);
    }
    // One agent: the bot runs on it, on the model the composer would pick, without asking.
    if let Some(only) = ready.first() {
        let agent = (*only, crate::harness::remembered(app, *only));
        flow::flow(app).agent = Some(agent);
    }
    flow::after_agent(app);
}

/// Whether it took `key`. The field gets the rest.
pub fn key(app: &mut App, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Tab => next(app, tx),
        Key::Enter => done(app, tx),
        // The field would let go of the focus on it.
        Key::Escape => {}
        // The app under the page took the focus, a composer loading its chat say.
        Key::Text(_) if !flow::flow(app).name.focused => tx.focus(FIELD, false),
        _ => return false,
    }
    true
}

/// The step, `t` seconds in.
pub fn page(app: &App, t: f32) -> Option<El> {
    const NAME: TextStyle = TextStyle::new(48.0, 300.0).lh(56.0).tracking(-0.03 * 48.0);
    let it = flow::shown(app)?;
    let caret = it.avatar.colour().map_or(Color::WHITE, |c| Color::srgb(c.fill));
    let field = text_input(&it.name, NAME)
        .key(FIELD)
        .single_line()
        .max_len(40)
        .spellcheck(false)
        .w(640.0)
        .h(56.0)
        .mt(24.0)
        .align(Align::Center)
        .color(Color::WHITE)
        .caret_color(caret)
        .label("Bot name")
        .no_focus_ring()
        .on_edit(|app: &mut App| &mut flow::flow(app).name)
        .on_input_change(|app: &mut App, _: &mut Tx| flow::flow(app).name_error = None);
    let names = NAMES.map(|name| {
        let ink = white(if it.name.text == name { 0.7 } else { 0.3 });
        let said = text(name)
            .font(line(15.0, 20.0))
            .color(ink)
            .motion(COLOURS)
            .group_color(white(0.6))
            .group_motion(FADE, FADE);
        button(format!("name/{name}"), name, move |app, _| set(app, name))
            .hover_group()
            .child(said)
    });
    let below = col()
        .w_full()
        .items_center()
        .child(field)
        .child(row().mt(12.0).gap(24.0).children(names))
        .children(it.name_error.as_deref().map(failure));
    let body = body()
        .child(rise(el().child(headline(app, "Nice.", "Now give it a name.")), t))
        .child(el().mt(72.0).child(face(app, &it.avatar, 200.0, "name", false)))
        .child(rise(below, t));
    let keys = hints([hint(&["⇥"], "Another name").does(next), hint(&["↵"], "Done").does(done)]);
    Some(step(body, keys, None))
}
