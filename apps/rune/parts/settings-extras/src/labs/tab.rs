use rune::{Curve, Easing, El, GridTrack, Side, Tx, col, el, row, text};
use ui_base::kit::{
    At, Button, Dialog, Entry, Item, Look, Menu, Size, Variant, grow, menu_trigger, segmented_radio, switch,
};
use ui_base::{App, icons::dray, icons::lucide, radius, type_};
use ui_settings_rows::HAS_ISLAND;

use super::voices::VOICES;
use super::{
    Accent, BUBBLES, Gender, Labs, Model, State, VOICE, delete_model, pick, picked, pictures, play_sample, set_voice,
    size,
};
use crate::island::{chevron, pref, save};
use crate::rows::card_fill;
use crate::{Os, os};

const VOICES_MENU: &str = "labs/voices";

/// The tab's body: a card for each experiment, the island's where there is one.
pub fn draw(app: &App) -> El {
    col()
        .w_full()
        .gap(1.0)
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .child(feed(app))
        .children(HAS_ISLAND.then(|| island(app)))
}

/// The Feed's card, as wide as the page: its words beside its picture.
fn feed(app: &App) -> El {
    let (look, on) = (app.look(), app.feed_on());
    let turn = move |app: &mut App, tx: &mut Tx| app.turn_feed(!on, tx);
    let about = "See what needs you and what has finished in one place. Dray opens on it while it's on";
    let words = col()
        .w(212.0)
        .shrink_by(0.0)
        .px(6.0)
        .py(6.0)
        .child(name(look, "Feed").on_press(turn))
        .child(line(look, about).pt(4.0))
        .child(
            row()
                .pt(12.0)
                .child(switch(look, "labs/feed", "Feed", on).on_press(turn)),
        );
    row()
        .w_full()
        .h(202.0)
        .padding(8.0)
        .gap(12.0)
        .fill(card_fill(look))
        .child(words)
        .child(col().grow(1.0).min_w(0.0).h_full().child(pictures::feed(app)))
}

/// Dray Island's two, side by side.
fn island(app: &App) -> El {
    let look = app.look();
    let mac = os(app) == Os::Mac;
    let blank = Labs::default();
    let my = app.part::<Labs>().unwrap_or(&blank);
    // Before the island has said: a Mac's carries the Python it runs in, where
    // Linux and Windows link the engine.
    let disk = my.model.map_or(if mac { 118e6 } else { 73e6 }, |m| m.total);
    let about = format!(
        "Hear bot replies read aloud when they finish. Takes {} of disk, and {} MB of memory while on",
        size(disk),
        if mac { 280 } else { 230 },
    );
    let voice = Card {
        key: "labs/voice",
        label: "Voice replies",
        about: &about,
        picture: pictures::voice(look),
        status: my.model.and_then(|m| progress(look, m)),
        extra: Some(voice_controls(app, my)),
        on: pref(app, VOICE) == Some("on"),
        turn: |app, on, _| set_voice(app, on),
    };
    let bubbles = Card {
        key: "labs/bubbles",
        label: "Message bubbles",
        about: "See replies from bots and tasks pop up on screen when they finish. Swipe one away to dismiss it",
        picture: pictures::bubbles(look, mac),
        status: None,
        extra: None,
        on: pref(app, BUBBLES) == Some("on"),
        turn: |app, on, _| save(app, BUBBLES, if on { "on" } else { "off" }),
    };
    if my.asking {
        ask_delete(app, my);
    }
    row()
        .w_full()
        .gap(1.0)
        .grid_columns(&[GridTrack::new(0.0, 1.0); 2])
        .children([voice, bubbles].map(|card| card.draw(look)))
}

/// What an experiment is called. A press on it is one on its switch.
fn name(look: &Look, label: &str) -> El {
    text(label)
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .truncate()
        .role("label")
        .focusable(false)
}

fn line(look: &Look, about: &str) -> El {
    text(about).font(type_::UI).color(look.c.muted_foreground).wrap()
}

struct Card<'a> {
    key: &'a str,
    label: &'a str,
    about: &'a str,
    picture: El,
    status: Option<El>,
    extra: Option<El>,
    on: bool,
    turn: fn(&mut App, bool, &mut Tx),
}

impl Card<'_> {
    /// Square where it meets the next: the grid rounds its own outer corners.
    fn draw(self, look: &Look) -> El {
        let (on, turn) = (self.on, self.turn);
        let label = name(look, self.label)
            .grow(1.0)
            .min_w(0.0)
            .on_press(move |app: &mut App, tx: &mut Tx| turn(app, !on, tx));
        let head = row().px(6.0).pt(12.0).gap(8.0).items_center().child(label).child(
            switch(look, self.key, self.label, on).on_press(move |app: &mut App, tx: &mut Tx| turn(app, !on, tx)),
        );
        col()
            .min_w(0.0)
            .padding(8.0)
            .fill(card_fill(look))
            .child(self.picture)
            .child(head)
            .child(line(look, self.about).px(6.0).pt(4.0).pb(6.0))
            // Keyed, so the bar coming and going leaves the controls the ones they were.
            .children(self.status.map(|e| e.key("status")))
            .children(self.extra.map(|e| e.key("extra").px(6.0).pb(6.0)))
    }
}

/// The download's bar and how far along it is, or why it stopped; nothing once
/// it is in or before it starts.
fn progress(look: &Look, model: Model) -> Option<El> {
    let c = &look.c;
    let words = |words: String| text(words).font(type_::UI);
    match model.state {
        State::Failed => Some(words("Download failed".into()).color(c.destructive).px(6.0).pb(8.0)),
        State::Downloading => {
            let share = if model.total > 0.0 {
                model.done / model.total
            } else {
                0.0
            };
            let percent = (share * 100.0).round();
            let filled = el()
                .key("labs/done")
                .h_full()
                .w_frac((percent / 100.0) as f32)
                .radius(3.0)
                .fill(c.foreground)
                .animated_changes()
                .frame_motion(Curve::tween(0.7, Easing::cubic(0.4, 0.0, 0.2, 1.0)));
            let bar = el()
                .w_full()
                .h(6.0)
                .radius(3.0)
                .clip_rounded(3.0)
                .fill(c.muted)
                .role("progressbar")
                .label("Downloading")
                .a11y_value(format!("{percent}%"))
                .child(filled);
            let line = format!("{} of {} · {percent}%", size(model.done), size(model.total));
            // The figures keep their places as they climb.
            let font = rune::TextStyle {
                features: "'tnum' 1",
                ..type_::UI
            };
            let line = text(line).font(font).color(c.muted_foreground);
            Some(col().w_full().gap(6.0).px(6.0).pb(10.0).child(bar).child(line))
        }
        _ => None,
    }
}

/// The voice picker, its sample, and the way to take the model off the disk.
fn voice_controls(app: &App, my: &Labs) -> El {
    let look = app.look();
    let voice = picked(app);
    let tool = |key: &str, name: &str, glyph| {
        Button::new(key)
            .name(name)
            .icon(glyph)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .build(look)
            .help(name)
    };
    let open = |app: &mut App, _: &mut Tx| {
        let voice = picked(app);
        app.part_mut::<Labs>().shown = Some((voice.accent, voice.gender));
        app.open_menu(VOICES_MENU, At::Key(VOICES_MENU.into(), Side::Bottom));
    };
    let trigger = Button::new(VOICES_MENU)
        .label(voice.name)
        .name(format!("Voice: {}", voice.name))
        .trailing(chevron(look))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .menu_open(app.menu(VOICES_MENU).is_some())
        .build(look);
    let trigger = menu_trigger(trigger, open);
    voices_menu(app, my);
    let play = tool("labs/play", "Play sample", &dray::PLAY)
        .on_press(|app: &mut App, _: &mut Tx| play_sample(app, picked(app)));
    let bin = my.model.is_some_and(|m| m.state == State::Ready).then(|| {
        tool("labs/delete", "Delete voice model", &lucide::TRASH2)
            .on_press(|app: &mut App, _: &mut Tx| app.part_mut::<Labs>().asking = true)
    });
    row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(trigger)
        .child(play)
        .child(grow())
        .children(bin)
}

/// The voices a group at a time, the menu kept open on a pick so one voice can
/// be tried after another.
fn voices_menu(app: &App, my: &Labs) {
    let Some(menu) = app.menu(VOICES_MENU) else { return };
    let look = app.look();
    let voice = picked(app);
    let (accent, gender) = my.shown.unwrap_or((voice.accent, voice.gender));
    let accents = [(Accent::Us, "US"), (Accent::Uk, "UK")];
    let genders = [(Gender::Female, "Female"), (Gender::Male, "Male")];
    // Each segment takes an even share of the rail, and picks one half of the pair.
    let to = |shown: (Accent, Gender)| {
        move |segment: El| {
            let pick = move |app: &mut App, _: &mut Tx| app.part_mut::<Labs>().shown = Some(shown);
            segment.grow(1.0).center().on_press(pick)
        }
    };
    let filter = |key, name, labels: [&str; 2], at: usize, shown: [(Accent, Gender); 2]| {
        segmented_radio(look, key, name, &labels, at, |i, e| to(shown[i])(e)).grow(1.0)
    };
    let filters = row()
        .w_full()
        .padding(4.0)
        .gap(4.0)
        .child(filter(
            "labs/accent",
            "Accent",
            accents.map(|a| a.1),
            accents.iter().position(|a| a.0 == accent).unwrap_or(0),
            accents.map(|a| (a.0, gender)),
        ))
        .child(filter(
            "labs/gender",
            "Gender",
            genders.map(|g| g.1),
            genders.iter().position(|g| g.0 == gender).unwrap_or(0),
            genders.map(|g| (accent, g.0)),
        ));
    let listed = VOICES.iter().filter(|v| (v.accent, v.gender) == (accent, gender));
    let rows = listed.map(|v| -> Entry<App> {
        Item::new(v.name)
            .checked(v == voice)
            .keep_open()
            .on_select(move |app: &mut App, _: &mut Tx| pick(app, v))
            .into()
    });
    let entries = [Entry::El(filters), Entry::Separator].into_iter().chain(rows).collect();
    app.float(|layer| {
        Menu::new("labs/voices/menu", menu.at.clone(), entries)
            .width(256.0)
            .build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None);
    });
}

fn ask_delete(app: &App, my: &Labs) {
    let look = app.look();
    let close = |app: &mut App, _: &mut Tx| app.part_mut::<Labs>().asking = false;
    let about = size(my.model.map_or(0.0, |m| m.total));
    let cancel = Button::new("labs/delete/cancel")
        .label("Cancel")
        .variant(Variant::Outline)
        .size(Size::Sm)
        .font(type_::medium(type_::UI))
        .build(look)
        .autofocus()
        .on_press(close);
    let delete = Button::new("labs/delete/go")
        .label("Delete")
        .variant(Variant::Danger)
        .size(Size::Sm)
        .font(type_::medium(type_::UI))
        .build(look)
        .on_press(|app: &mut App, _: &mut Tx| delete_model(app));
    app.float(|layer| {
        Dialog::alert("labs/delete/dialog", "Delete the voice model?")
            .description(format!(
                "Voice replies turn off. Turning them back on downloads it again, about {about}."
            ))
            .footer([cancel, delete])
            .build(look, layer, close);
    });
}
