//! `TranscriptionSettings.tsx`: models, where they run, and the microphone.
//!
//! Nothing ships downloaded, so the list is the whole first run: the composer's
//! mic sends the reader here rather than fetching hundreds of megabytes on a
//! press meant to start talking.

use rune::{
    Anim, Color, Cursor, Curve, Easing, El, Icon, Side, TextDecoration, TextStyle, Tx, col, el, icon, row, text,
};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{At, Button, Item, Look, Menu, Size, Variant, menu_trigger, switch};
use ui_base::{App, fade, radius, type_};
use ui_settings_rows::{CardRow, ConfirmOrKeep, IconTile, Section, card, divided, note, notes};

use crate::state::{self, Got, LOCAL, MACHINE, Machine, Model, Status, Transcription, server_name, too_old};

const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::XS
};

/// `text-[0.8rem]`, the small button's.
const SMALL: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(12.8, 500.0)
};

/// Four menus hang off this tab, each named for its trigger's own key.
const ON: &str = "transcription/on";
const OF: &str = "transcription/of";
const DEVICE: &str = "transcription/device";
const LANGUAGE: &str = "transcription/language";
const MUTE: &str = "transcription/mute";

/// GB past 1000MB: "1187 MB" is a number the reader has to convert before it
/// says anything about their disk.
pub fn format_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{} MB", mb.round())
    }
}

/// The catalog names languages where they fit and counts them where they don't,
/// and only a count leaves a question open.
pub fn counted(languages: &str) -> bool {
    let number = languages.strip_suffix(" languages").unwrap_or_default();
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// What a machine's row says under its name in "Transcribe on", and whether it
/// can be picked at all.
pub fn machine_line(machine: Option<&Machine>, name: &str) -> (String, bool) {
    let status = match machine {
        None => return ("Reading…".into(), true),
        // An older Dray takes a phone's upload but can't list its models: still
        // a place to send words, only not one this page can manage.
        Some(Err(e)) if too_old(e) => return (format!("Update Dray on {name} to manage its models here"), true),
        Some(Err(e)) => return (e.clone(), false),
        Some(Ok(status)) => status,
    };
    if let Some(why) = &status.unsupported {
        return (why.clone(), false);
    }
    if !status.ready {
        let none = status.installed.is_empty();
        return (
            if none { "No model downloaded" } else { "No model picked" }.into(),
            true,
        );
    }
    let model = status
        .models
        .iter()
        .find(|m| Some(&m.id) == status.selected_model.as_ref());
    (model.map_or("Ready", |m| &m.name).into(), true)
}

/// Which machine each half of the page is about.
#[derive(Debug, PartialEq)]
pub struct Where {
    /// The saved pick, listed or not. A click compares against this one, so
    /// picking this machine still clears an offline server's.
    pub picked: String,
    /// Every machine to choose from, this one first.
    pub machines: Vec<String>,
    /// The pick, or this machine where it names one not listed.
    pub transcribe_on: String,
    /// Whose models the list shows.
    pub shown: String,
}

impl Where {
    pub fn of(state: &Transcription, here: &Status) -> Where {
        let picked = here.transcribe_on.clone().unwrap_or(LOCAL.into());
        let machines: Vec<_> = std::iter::once(LOCAL.to_string())
            .chain(state.servers.iter().map(|s| s.id.clone()))
            .collect();
        let listed = |id: &String| machines.contains(id);
        let transcribe_on = Some(&picked).filter(|id| listed(id)).cloned().unwrap_or(LOCAL.into());
        let shown = state
            .viewing
            .as_ref()
            .filter(|id| listed(id))
            .unwrap_or(&transcribe_on)
            .clone();
        Where {
            picked,
            machines,
            transcribe_on,
            shown,
        }
    }
}

/// The tab's body, as it stands.
pub fn body(app: &App) -> El {
    let look = app.look();
    let nothing = Transcription::default();
    let state = app.part::<Transcription>().unwrap_or(&nothing);
    let here = match state.machines.get(LOCAL) {
        None => return sentence(look, "Reading transcription settings…"),
        Some(Err(e)) => return sentence(look, &format!("Could not read transcription settings: {e}")),
        Some(Ok(status)) => status,
    };
    let at = Where::of(state, here);
    col()
        .w_full()
        .gap(16.0)
        // React moves nothing here but the download's bar and the switch.
        .instant_changes()
        // Only once there is somewhere else to send it: a choice of one asks nothing.
        .children((!state.servers.is_empty()).then(|| transcribe_on(app, state, &at)))
        .child(models(app, state, &at))
        .child(input(app, here))
        .child(footnotes(look, state, &at))
}

fn sentence(look: &Look, words: &str) -> El {
    row().w_full().px(4.0).child(
        text(words)
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .wrap()
            .shrink(),
    )
}

fn transcribe_on(app: &App, state: &Transcription, at: &Where) -> El {
    let look = app.look();
    let line = |id: &str| machine_line(state.machines.get(id), &server_name(state, id));
    // Rows while they fit; past three servers they push the models below the
    // fold, so one menu holds them.
    if state.servers.len() > 3 {
        if app.menu(ON).is_some() {
            let items = at.machines.iter().map(|id| {
                let (detail, able) = line(id);
                let name = server_name(state, id);
                let (picked, id, on) = (at.picked.clone(), id.clone(), *id == at.transcribe_on);
                Item::new(format!("{name} {detail}"))
                    .drawn(machine_choice(look, &id, &name, &detail, on))
                    .checked(on)
                    .disabled(!able)
                    .on_select(move |app: &mut App, _: &mut Tx| pick(app, &picked, &id))
            });
            let menu = Menu::new(ON, At::Key(ON.into(), Side::Bottom), items.map(Into::into).collect());
            float(app, menu);
        }
        let id = &at.transcribe_on;
        let label = machine_label(
            look,
            id,
            &server_name(state, id),
            &line(id).0,
            type_::medium(type_::XS),
            None,
        );
        let chevron = icon(&lucide::CHEVRON_DOWN, 16.0).color(look.c.foreground).dim(0.6);
        let trigger = Button::new(ON)
            .name(format!("{}, {}", server_name(state, id), line(id).0))
            .variant(Variant::Outline)
            .trailing(row().w_full().gap(6.0).items_center().child(label).child(chevron))
            .menu_open(app.menu(ON).is_some())
            .build(look)
            .w_full()
            // `h-auto p-3`, the border included: a name's line and its detail's.
            .h(26.0 + type_::UI.line_height + type_::XS.line_height)
            .px(13.0);
        return Section::new("Transcribe on")
            .child(opens(trigger, ON))
            .build(look)
            .key("on");
    }
    let count = at.machines.len();
    let rows = at.machines.iter().enumerate().map(|(i, id)| {
        let (detail, able) = line(id);
        let row = machine_row(
            look,
            id,
            &server_name(state, id),
            &detail,
            able,
            *id == at.transcribe_on,
        );
        let row = row.corners(row_corners(i, count));
        if !able {
            return row.disabled(true);
        }
        let (picked, id) = (at.picked.clone(), id.clone());
        row.on_press(move |app: &mut App, _: &mut Tx| pick(app, &picked, &id))
            .role("radio")
    });
    let list = radios(look, "Transcribe on", rows);
    Section::new("Transcribe on").child(list).build(look).key("on")
}

/// One choice of several, its rows split by the page's own tone in every
/// palette, where a card's own line may be another.
fn radios(look: &Look, label: &str, rows: impl IntoIterator<Item = El>) -> El {
    let rows = divided(rows, look.c.background).role("radiogroup").label(label);
    card(look, [rows])
}

/// `first:rounded-t-xl last:rounded-b-xl`, under a row's hover and its ring.
fn row_corners(at: usize, count: usize) -> [f32; 4] {
    let top = if at == 0 { radius::XL } else { 0.0 };
    let foot = if at + 1 == count { radius::XL } else { 0.0 };
    [top, top, foot, foot]
}

fn pick(app: &mut App, picked: &str, id: &str) {
    let state = app.part_mut::<Transcription>();
    state.confirming = None;
    state.viewing = None;
    if picked != id {
        state::set_transcribe_on(app, id);
    }
}

/// One machine dictation can run on. The whole row is the control.
fn machine_row(look: &Look, id: &str, name: &str, detail: &str, able: bool, selected: bool) -> El {
    let c = &look.c;
    let glyph: &'static Icon = if id == LOCAL { &dray::LAPTOP } else { &dray::SERVERS };
    let ink = if able { c.foreground } else { c.muted_foreground };
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(text(name).font(type_::medium(type_::UI)).color(ink).truncate())
        .child(text(detail).font(type_::XS).color(c.muted_foreground).truncate());
    let e = row()
        .key(format!("transcription/machine/{id}"))
        .role("radio")
        .label(format!("{name} {detail}"))
        .checked(selected)
        .w_full()
        .min_h(48.0)
        .gap(12.0)
        .padding(8.0)
        .items_center()
        .focus_ring(2.0, 0.0, c.ring)
        .child(IconTile::new(glyph).dim(!able).build(look))
        .child(words)
        .children(selected.then(|| icon(&lucide::CHECK, 16.0).color(c.accent_add).mr(4.0)));
    if able && !selected {
        e.cursor(Cursor::Pointer)
            .hover_fill(c.veil_raised)
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        e
    }
}

/// A machine's icon, name and state, for the "Transcribe on" menu and its
/// trigger. `lit` is the ink it all takes under a menu's highlight.
fn machine_label(look: &Look, id: &str, name: &str, detail: &str, small: TextStyle, lit: Option<Color>) -> El {
    let c = &look.c;
    let ink = |e: El, rest: Color| {
        let e = e.color(rest);
        if let Some(lit) = lit { e.group_color(lit) } else { e }
    };
    let glyph: &'static Icon = if id == LOCAL { &lucide::LAPTOP } else { &lucide::SERVER };
    let words = col()
        .shrink()
        .child(ink(text(name).font(type_::medium(type_::UI)), c.foreground).truncate())
        .child(ink(text(detail).font(small), c.muted_foreground).truncate());
    row()
        .grow(1.0)
        .shrink()
        .gap(12.0)
        .items_center()
        .child(ink(icon(glyph, 16.0), c.muted_foreground))
        .child(words)
}

/// A row of the "Transcribe on" menu: the kit draws none of a row given to it
/// whole, so the padding and the check are here.
fn machine_choice(look: &Look, id: &str, name: &str, detail: &str, on: bool) -> El {
    let lit = look.var("--accent-foreground");
    let check = icon(&lucide::CHECK, 16.0)
        .color(look.var("--popover-foreground"))
        .group_color(lit);
    let check = col()
        .pin(None, Some(0.0), Some(8.0), Some(0.0))
        .justify_center()
        .child(check);
    row()
        .pl(6.0)
        .pr(32.0)
        .py(4.0)
        .items_center()
        .child(machine_label(look, id, name, detail, type_::XS, Some(lit)))
        .children(on.then_some(check))
}

fn models(app: &App, state: &Transcription, at: &Where) -> El {
    let look = app.look();
    let name = server_name(state, &at.shown);
    let several = at.machines.len() > 1;
    let list = match state.machines.get(&at.shown) {
        None => sentence(look, &format!("Reading {name}'s models…")),
        Some(Err(e)) if too_old(e) => sentence(
            look,
            &format!(
                "{name} runs an older Dray, which cannot list its models here. Update it, or manage them on that machine."
            ),
        ),
        Some(Err(e)) => sentence(look, &format!("Could not read {name}'s models: {e}")),
        Some(Ok(Status {
            unsupported: Some(why), ..
        })) => sentence(look, why),
        Some(Ok(status)) => {
            let count = status.models.len();
            let rows = status.models.iter().enumerate().map(|(i, model)| {
                let row = ModelRow {
                    server: &at.shown,
                    model,
                    installed: status.installed.contains(&model.id),
                    selected: status.selected_model.as_ref() == Some(&model.id),
                    recommended: status.recommended == model.id,
                    got: state.downloads.get(&at.shown).and_then(|d| d.get(&model.id)).copied(),
                    failed: state.failed.get(&at.shown).and_then(|d| d.get(&model.id)),
                    confirming: state.confirming.as_ref() == Some(&model.id),
                };
                let language = (!model.picks.is_empty()).then(|| language(app, &at.shown, model, &status.language));
                row.draw(look, language).corners(row_corners(i, count))
            });
            radios(look, "Transcription model", rows)
        }
    };
    // Every machine's models are a click away, whichever is in use: a server's
    // are downloaded from here too.
    let action = several.then(|| {
        if app.menu(OF).is_some() {
            let items = at.machines.iter().map(|id| {
                let (on, id) = (*id == at.shown, id.clone());
                Item::new(server_name(state, &id))
                    .checked(on)
                    .on_select(move |app: &mut App, _: &mut Tx| {
                        let state = app.part_mut::<Transcription>();
                        state.confirming = None;
                        state.viewing = Some(id.clone());
                    })
            });
            let menu = Menu::new(OF, At::Key(OF.into(), Side::Bottom), items.map(Into::into).collect());
            float(app, menu.align_end());
        }
        select(look, OF, &name, app.menu(OF).is_some(), look.c.muted_foreground)
            .mt(-4.0)
            .mb(-4.0)
    });
    let mut section = Section::new(if several { "Models" } else { "Model" }).child(list);
    if let Some(action) = action {
        section = section.action(action);
    }
    section.build(look).key("models")
}

/// One model: what it is, how big, and the one thing to do with it. It can't be
/// downloading and installed at once, which keeps the row to a single button.
struct ModelRow<'a> {
    server: &'a str,
    model: &'a Model,
    installed: bool,
    selected: bool,
    recommended: bool,
    got: Option<Got>,
    /// Why its last download failed.
    failed: Option<&'a String>,
    /// The bin was pressed, and the row waits to be told twice.
    confirming: bool,
}

impl ModelRow<'_> {
    fn key(&self, part: &str) -> String {
        format!("transcription/model/{}{part}", self.model.id)
    }

    /// A press that acts on this row's model.
    fn on(&self, act: impl Fn(&mut App, &str, &str) + 'static) -> impl Fn(&mut App, &mut Tx) + 'static {
        let (server, model) = (self.server.to_string(), self.model.id.clone());
        move |app, _| act(app, &server, &model)
    }

    /// A row is read out by what it says, as a browser names a radio.
    fn spoken(&self) -> String {
        let badge = if self.recommended { " Recommended" } else { "" };
        let name = format!("{}{badge}", self.model.name);
        match self.got {
            Some(got) => format!("{name} {}%", got.percent()),
            None => format!(
                "{name} {} · {}",
                self.model.languages,
                format_size(self.model.size_bytes)
            ),
        }
    }

    fn draw(&self, look: &Look, language: Option<El>) -> El {
        let c = &look.c;
        // Only a downloaded model can be picked. A download is too big a thing
        // to start by clicking a row, so that keeps its own button.
        let pickable = self.installed && !self.selected;
        let faint = !self.installed && self.got.is_none();
        // The picked model's tile carries the check in place of the wave.
        let tile = match self.selected {
            true => IconTile::new(icon(&dray::CHECK, 16.0).color(c.accent_add)),
            false => IconTile::new(&dray::WAVEFORM).dim(faint),
        };
        let name = text(&self.model.name)
            .font(type_::medium(type_::UI))
            .color(if faint { c.muted_foreground } else { c.foreground })
            .truncate();
        let words = col()
            .grow(1.0)
            .shrink()
            // A count and its link, whatever a language beside them asks for.
            .min_w(92.0)
            .gap(4.0)
            .child(
                row()
                    .gap(8.0)
                    .items_center()
                    .child(name)
                    .children(self.recommended.then(|| badge(look))),
            )
            .child(match self.got {
                Some(got) => bar(look, got),
                None => self.about(look),
            })
            .children(self.failed.map(|why| {
                let line = text(why.as_str()).font(type_::XS).color(c.destructive);
                line.wrap_anywhere().selectable(true)
            }));
        let mut e = row()
            .key(self.key(""))
            .label(self.spoken())
            .w_full()
            .min_h(48.0)
            .gap(12.0)
            .padding(8.0)
            .items_center();
        if pickable {
            e = e
                .cursor(Cursor::Pointer)
                .hover_fill(c.veil_raised)
                .hover_motion(Anim::INSTANT, Anim::INSTANT)
                .focus_ring(2.0, 0.0, c.ring)
                .press_on_return()
                .on_press(self.on(pick_model));
        }
        if self.installed {
            e = e.role("radio").checked(self.selected);
        }
        e.child(tile.build(look))
            .child(words)
            .child(self.controls(look, pickable, language))
    }

    /// Languages first: they decide whether the model is any use at all, the
    /// size only what it costs. A count links to the list a name already gives.
    fn about(&self, look: &Look) -> El {
        let ink = look.c.muted_foreground;
        let quiet = |s: &str| text(s).font(type_::XS).color(ink);
        let languages = &self.model.languages;
        let languages = if counted(languages) {
            let repo = self.model.repo.clone();
            // `underline-offset-2`: Rune measures from a pixel lower than a browser.
            let line = TextDecoration::underline(0..languages.len()).dotted().offset(1.0);
            row()
                .key(self.key("/languages"))
                .gap(4.0)
                .items_center()
                .hover_group_pointer()
                .hover_motion(Anim::INSTANT, Anim::INSTANT)
                .cursor(Cursor::Pointer)
                .child(quiet(languages).group_color(look.c.foreground).text_decoration(line))
                .child(
                    icon(&lucide::EXTERNAL_LINK, 12.0)
                        .color(ink)
                        .group_color(look.c.foreground),
                )
                .on_press(move |_: &mut App, tx: &mut Tx| {
                    if let Err(e) = tx.open_url(&format!("https://huggingface.co/{repo}")) {
                        log::warn!("could not open a link: {e:?}");
                    }
                })
                .label(languages)
        } else {
            quiet(languages).wrap().max_w_full()
        };
        row()
            .flex_wrap()
            .gaps(0.0, 4.0)
            .items_center()
            .child(languages)
            .child(quiet("·").a11y_hidden())
            .child(quiet(&format_size(self.model.size_bytes)))
    }

    /// `language` goes first, so the scores and the button keep their columns.
    fn controls(&self, look: &Look, pickable: bool, language: Option<El>) -> El {
        let c = &look.c;
        let name = &self.model.name;
        // Only the language gives way in a narrow window.
        let mut e = row().shrink().gap(12.0).items_center();
        // Inside the row's own target, so a press between its buttons picks nothing.
        if pickable {
            e = e.on_press(|_: &mut App| {}).focusable(false).role("group");
        }
        if let Some(got) = self.got {
            let percent = text(format!("{}%", got.percent()))
                .key("percent")
                .font(TABULAR)
                .color(c.muted_foreground);
            let stop = ghost(
                look,
                self.key("/cancel"),
                &lucide::X,
                &format!("Cancel downloading {name}"),
            );
            return e
                .children(language)
                .child(percent)
                .child(stop.on_press(self.on(state::cancel_download)));
        }
        if self.installed && self.confirming {
            // Asked in the row: a dialog would take the whole window over a file
            // Download gets back.
            let ask = ConfirmOrKeep::new(self.key("/ask"), format!("Delete {name}"), format!("Keep {name}"));
            let settle = |app: &mut App| app.part_mut::<Transcription>().confirming = None;
            let delete = self.on(move |app, server, model| {
                settle(app);
                state::remove(app, server, model);
            });
            return e.child(ask.small().build(look, delete, move |app, _| settle(app)));
        }
        e = e
            .children(language)
            .child(score(look, "Speed", &lucide::ZAP, self.model.speed))
            .child(score(look, "Accuracy", &lucide::CROSSHAIR, self.model.accuracy));
        e.child(if self.installed {
            // Asks first: hundreds of megabytes, a few pixels from the row that
            // picks the model, and no undo.
            ghost(look, self.key("/delete"), &lucide::TRASH2, &format!("Delete {name}"))
                .on_press(self.on(|app, _, model| app.part_mut::<Transcription>().confirming = Some(model.into())))
        } else {
            ghost(
                look,
                self.key("/download"),
                &lucide::DOWNLOAD,
                &format!("Download {name}"),
            )
            .on_press(self.on(state::download))
        })
    }
}

/// What `model` is told to expect, ahead of its scores. Its menu holds every
/// language it has a pack for, and a pick fetches the one it needs.
fn language(app: &App, server: &str, model: &Model, picked: &str) -> El {
    if app.menu(LANGUAGE).is_some() {
        let items = model.picks.iter().map(|language| {
            let (server, model, code) = (server.to_string(), model.id.clone(), language.code.clone());
            let on = code == picked;
            Item::new(&language.name)
                .checked(on)
                .on_select(move |app: &mut App, _: &mut Tx| {
                    app.part_mut::<Transcription>().confirming = None;
                    if !on {
                        state::select_language(app, &server, &model, &code);
                    }
                })
        });
        let menu = Menu::new(
            LANGUAGE,
            At::Key(LANGUAGE.into(), Side::Bottom),
            items.map(Into::into).collect(),
        );
        float(app, menu.min_width(224.0).max_height(320.0).align_end());
    }
    let name = model
        .picks
        .iter()
        .find(|l| l.code == picked)
        .map_or(picked, |l| &l.name);
    let open = app.menu(LANGUAGE).is_some();
    // Wider, the longest names would push the size under the model's name to a second line.
    select(app.look(), LANGUAGE, name, open, app.look().c.muted_foreground)
        .max_w(176.0)
        .shrink()
}

/// A pick closes a question open on another row, so the red button never
/// outlives the reader's attention on it.
fn pick_model(app: &mut App, server: &str, model: &str) {
    app.part_mut::<Transcription>().confirming = None;
    state::select_model(app, server, model);
}

fn badge(look: &Look) -> El {
    let c = &look.c;
    let word = TextStyle {
        line_height: 11.0,
        ..type_::TINY
    };
    row()
        .px(6.0)
        .py(2.0)
        .radius(radius::MD)
        .fill(fade(c.accent_add, 0.15))
        .child(text("Recommended").font(word).color(c.accent_add))
}

/// The download's bar, off the same numbers as the percentage beside it.
fn bar(look: &Look, got: Got) -> El {
    let done = got.percent().min(100) as f32 / 100.0;
    let slide = Curve::tween(0.3, Easing::cubic(0.4, 0.0, 0.2, 1.0));
    el().w_full()
        .h(4.0)
        .clip_corners([2.0; 4])
        .radius(2.0)
        .fill(fade(look.c.foreground, 0.2))
        .child(
            el().h(4.0)
                .w_frac(done)
                .fill(look.c.accent_add)
                .animated_changes()
                .frame_motion(slide),
        )
}

/// One of the two model scores, as a bar behind a mark. Not the number, which
/// promises a precision these don't have: they are Handy's own catalog scores,
/// good only for choosing between two models.
fn score(look: &Look, label: &str, glyph: &'static Icon, value: u32) -> El {
    let c = &look.c;
    let meter = el()
        .role("meter")
        .label(label)
        .range_value(value.into(), 0.0, 100.0)
        .size(40.0, 4.0)
        .radius(2.0)
        .fill(fade(c.foreground, 0.2))
        .child(
            el().h(4.0)
                .w_frac(value as f32 / 100.0)
                .radius(2.0)
                .fill(fade(c.foreground, 0.8)),
        );
    row()
        .key(label)
        .gap(6.0)
        .items_center()
        .help(format!("{label} {value} of 100"))
        .child(icon(glyph, 12.0).color(c.muted_foreground))
        .child(meter)
}

fn input(app: &App, here: &Status) -> El {
    let look = app.look();
    // The system's default is a real choice, so it is an entry in the menu
    // rather than the state of having picked nothing.
    let device = here.selected_device.as_ref();
    let device = device.filter(|name| here.devices.iter().any(|d| d.name == **name));
    if app.menu(DEVICE).is_some() {
        let default = Item::new("System default")
            .checked(device.is_none())
            .on_select(|app: &mut App, _: &mut Tx| state::select_device(app, None));
        let named = here.devices.iter().map(|d| {
            let name = d.name.clone();
            Item::new(&d.name)
                .checked(device == Some(&d.name))
                .on_select(move |app: &mut App, _: &mut Tx| state::select_device(app, Some(&name)))
        });
        let items = std::iter::once(default).chain(named).map(Into::into).collect();
        float(
            app,
            Menu::new(DEVICE, At::Key(DEVICE.into(), Side::Bottom), items).align_end(),
        );
    }
    let label = device.map_or("System default", |d| d);
    let title = |words: &str| {
        let title = text(words).font(type_::medium(type_::UI)).color(look.c.foreground);
        title.truncate().self_start()
    };
    let mut microphone = CardRow::new(title("Microphone").key("transcription/device-title"))
        .icon(IconTile::new(&dray::MICROPHONE).build(look))
        .child(
            select(look, DEVICE, label, app.menu(DEVICE).is_some(), look.c.foreground)
                .labelled_by("transcription/device-title"),
        );
    if here.devices.is_empty() {
        microphone = microphone.detail("No microphone was found.");
    }
    let mute = !here.mute_while_recording;
    let words = "Mute while recording";
    // The switch's own label, so a press on the words flips the switch.
    let label = title(words)
        .key("transcription/mute-label")
        .on_press(move |app: &mut App| state::set_mute(app, mute))
        .focusable(false)
        .role("label");
    let muting = CardRow::new(label).icon(IconTile::new(&dray::MUTE).build(look)).child(
        switch(look, MUTE, words, here.mute_while_recording).on_press(move |app: &mut App| state::set_mute(app, mute)),
    );
    let rows = card(look, [microphone.build(look), muting.build(look)]);
    Section::new("Input").child(rows).build(look).key("input")
}

fn footnotes(look: &Look, state: &Transcription, at: &Where) -> El {
    let runs = if at.shown != LOCAL {
        let name = server_name(state, &at.shown);
        format!("Models download to {name}. Dictation sent there, from here or a phone, uses the one picked")
    } else if at.transcribe_on != LOCAL {
        format!("Transcription runs on {}", server_name(state, &at.transcribe_on))
    } else {
        "Transcription runs on this computer. Audio never leaves it".into()
    };
    let whose = (!state.servers.is_empty()).then(|| {
        let words =
            format!("The microphone is always this {MACHINE}'s. A server turns the recording into text and deletes it");
        note(look, &lucide::SERVER, words)
    });
    let muting = "Muting keeps what's playing out of the transcript, and unmutes when recording stops";
    let lines = [
        Some(note(look, &lucide::SHIELD_CHECK, runs)),
        whose,
        Some(note(look, &lucide::VOLUME_X, muting)),
    ];
    notes(lines.into_iter().flatten()).key("notes")
}

/// The small outlined button a menu hangs off: what is picked, and a chevron.
/// `rest` is its ink until hovered or open: one in a heading wears the heading's.
fn select(look: &Look, key: &'static str, label: &str, open: bool, rest: Color) -> El {
    let c = &look.c;
    let inside = row()
        .shrink()
        .gap(4.0)
        .items_center()
        .child(
            text(label)
                .font(SMALL)
                .color(if open { c.foreground } else { rest })
                .group_color(c.foreground)
                .truncate(),
        )
        .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(c.muted_foreground));
    let button = Button::new(key)
        .name(label)
        .variant(Variant::Outline)
        .size(Size::Sm)
        .trailing(inside)
        .menu_open(open)
        .build(look)
        .max_w(224.0)
        // `px-2.5 pr-2`, the border included.
        .pl(11.0)
        .pr(9.0);
    opens(button, key)
}

/// Makes `trigger` open the menu named for it.
fn opens(trigger: El, key: &'static str) -> El {
    menu_trigger(trigger, move |app: &mut App, _: &mut Tx| {
        app.open_menu(key, At::Key(key.into(), Side::Bottom))
    })
}

fn float(app: &App, menu: Menu<App>) {
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// A row's own quiet icon button.
fn ghost(look: &Look, key: String, glyph: &'static Icon, name: &str) -> El {
    Button::new(key)
        .icon(glyph)
        .name(name)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Server, Status};

    fn status(ready: bool, installed: &[&str], picked: Option<&str>) -> Status {
        Status {
            models: vec![Model {
                id: "m".into(),
                name: "Parakeet".into(),
                ..Model::default()
            }],
            installed: installed.iter().map(|s| s.to_string()).collect(),
            selected_model: picked.map(Into::into),
            ready,
            ..Status::default()
        }
    }

    #[test]
    fn sizes_turn_to_gigabytes_past_a_thousand() {
        assert_eq!(format_size(218_447_552), "218 MB");
        assert_eq!(format_size(731_357_568), "731 MB");
        assert_eq!(format_size(1_187_000_000), "1.2 GB");
        assert_eq!(format_size(1_000_000_000), "1.0 GB");
    }

    #[test]
    fn only_a_count_of_languages_links_out() {
        assert!(counted("28 languages"));
        for named in [
            "English",
            "English, German, Spanish, French",
            " languages",
            "28 languages, and more",
            "x languages",
        ] {
            assert!(!counted(named), "{named}");
        }
    }

    #[test]
    fn a_machines_line_says_where_it_stands() {
        let line = |m: Option<Machine>| machine_line(m.as_ref(), "studio");
        let says = |s: &str, able| (s.to_string(), able);
        assert_eq!(line(None), says("Reading…", true));
        assert_eq!(
            line(Some(Err("unknown command `transcription_status`".into()))),
            says("Update Dray on studio to manage its models here", true)
        );
        assert_eq!(line(Some(Err("gone".into()))), says("gone", false));
        assert_eq!(
            line(Some(Ok(status(false, &[], None)))),
            says("No model downloaded", true)
        );
        assert_eq!(
            line(Some(Ok(status(false, &["m"], None)))),
            says("No model picked", true)
        );
        assert_eq!(line(Some(Ok(status(true, &["m"], Some("m"))))), says("Parakeet", true));
        assert_eq!(line(Some(Ok(status(true, &["m"], Some("left"))))), says("Ready", true));
        let mut old = status(true, &["m"], Some("m"));
        old.unsupported = Some("No AVX2".into());
        assert_eq!(line(Some(Ok(old))), says("No AVX2", false));
    }

    #[test]
    fn a_pick_that_is_not_listed_reads_as_this_machine_and_is_kept() {
        let mut state = Transcription {
            servers: vec![Server {
                id: "s".into(),
                ..Server::default()
            }],
            ..Transcription::default()
        };
        let mut here = status(true, &[], None);
        here.transcribe_on = Some("offline".into());
        let at = Where::of(&state, &here);
        assert_eq!(
            (at.picked.as_str(), at.transcribe_on.as_str(), at.shown.as_str()),
            ("offline", LOCAL, LOCAL)
        );

        // The list follows the pick until the reader looks at another's.
        here.transcribe_on = Some("s".into());
        assert_eq!(Where::of(&state, &here).shown, "s");
        state.viewing = Some(LOCAL.into());
        assert_eq!(Where::of(&state, &here).shown, LOCAL);
        state.viewing = Some("gone".into());
        assert_eq!(Where::of(&state, &here).shown, "s");
    }
}
