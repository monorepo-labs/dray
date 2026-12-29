//! `ModelSelector.tsx`: which agent, on which model, and how hard it works. One
//! control, since the three are one decision.

use rune::{Color, Curve, Easing, El, Side, Tx, col, el, icon, row, text};
use ui_base::agents::{agent_label, agent_mark, effort_label, picker_agents};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::{Effort, Model, ModelId};
use ui_base::icons::lucide;
use ui_base::kit::{
    At, Button, Entry, Item, Look, Menu, Size, Tip, Variant, menu_trigger, shadows, shortcut_keys, shortcut_keys_lit,
    switch,
};
use ui_base::store::{Control, offers_fast};
use ui_base::{App, Shortcut, fade, hint, radius, shortlist, type_};

use crate::binding::{Binding, For, read_start};
use crate::library::Library;
use crate::{provider, recheck};

const SLIDE: Curve = Curve::tween(0.15, Easing::cubic(0.0, 0.0, 0.2, 1.0));
/// The menu's least width, inside its padding.
const HEAD_MIN: f32 = MIN - 8.0;
const MIN: f32 = 232.0;
const FADE: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// The trigger, with its menu and its shortlist floated while they are up.
pub fn picker(app: &App, of: For) -> El {
    let bound = Binding::of(app, &of);
    menu(app, &of, &bound);
    crate::library::float(app, &of, &bound);
    let trigger = trigger(app, &of, &bound);
    match &of {
        // Its list is asked for as it comes on screen, and with each agent.
        For::Start(pick, server) => {
            let (harness, server) = (pick.harness, server.clone());
            let asks = el().key(format!("start/models/{server}/{}", harness.wire_name()));
            let asks = asks.on_mount(move |app: &mut App, _: &mut Tx| read_start(app, &server, harness));
            row().items_center().child(trigger).child(asks)
        }
        _ => trigger,
    }
}

/// The unset sentinel is no name. A pick the list doesn't hold, as on an agent
/// that lists none until it is signed in, drops its `provider/` path.
pub fn name(bound: &Binding) -> String {
    let own = bound.picked().map(|model| model.label.as_str());
    match own.or_else(|| bound.local_name()) {
        Some(label) => label.into(),
        None if bound.model.is_unset() => "Select Model".into(),
        None => bound.model.as_str().rsplit('/').next().unwrap_or_default().into(),
    }
}

/// A toolbar picker's button, holding its fill while its menu is open. One that
/// is locked still opens its tooltip, which says why.
pub fn toolbar_button(app: &App, id: &'static str, button: Button, locked: bool, tint: Option<Color>) -> El {
    let open = app.menu(id).is_some();
    let button = button.variant(Variant::Ghost).size(Size::Sm).menu_open(open);
    // `px-1.5`, and the border CSS counts beside it.
    let e = button.build(app.look()).px(7.0);
    let soft = app.look().fill_soft();
    let e = match (open, tint) {
        (_, Some(tint)) => e.hover_fill(tint),
        (true, None) => e.fill(soft).hover_fill(soft),
        (false, None) => e,
    };
    if locked { e.opacity(0.5) } else { e }
}

/// The label in a [`toolbar_button`], in full ink while its menu is open.
pub fn toolbar_label(app: &App, id: &str, words: String) -> El {
    let c = &app.look().c;
    let ink = match app.menu(id) {
        Some(_) => c.foreground,
        None => c.muted_foreground,
    };
    let words = text(words).font(type_::medium(type_::UI)).color(ink);
    words.group_color(c.foreground).min_w(0.0).truncate()
}

fn trigger(app: &App, of: &For, bound: &Binding) -> El {
    let id = of.id();
    let c = &app.look().c;
    // A step back from the model, which they qualify.
    let aside = |words: &'static str| {
        let ink = fade(c.muted_foreground, 0.6);
        text(words).font(type_::medium(type_::UI)).color(ink).shrink_by(0.0)
    };
    let fast = bound.fast && offers_fast(bound.harness, bound.picked());
    let words = row()
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(toolbar_label(app, id, name(bound)))
        .children(bound.effort.map(|e| aside(effort_label(e))))
        .children(fast.then(|| aside("Fast")));
    let button = Button::new(id)
        .name("Switch model")
        .leading(agent_mark(app, bound.harness, 14.0, c.muted_foreground))
        .trailing(words);
    let locked = bound.locked(Control::Model);
    let tip = match locked {
        true => Tip::new("Model can't be changed mid-turn"),
        false => Tip::new("Switch model").keys(hint(app, &[Shortcut::ModelNext])),
    };
    let of = of.clone();
    let e = menu_trigger(
        toolbar_button(app, id, button, locked, None),
        move |app: &mut App, _| match app.menu(of.id()) {
            Some(_) => app.menu = None,
            None => open(app, &of),
        },
    );
    app.tip(id, e, tip)
}

/// Opens the menu, and looks again for what its reader may just have installed
/// or signed in to.
pub fn open(app: &mut App, of: &For) {
    let bound = Binding::of(app, of);
    let locked = bound.locked(Control::Model);
    // An added agent lists nothing while signed out, and its sign-in runs in a
    // terminal Dray can't watch.
    let unlisted = matches!(bound.harness, Harness::Acp(_)) && bound.models.is_empty();
    let server = bound.server;
    recheck::missing(app, &server);
    if unlisted {
        of.refresh(app);
    }
    if !locked {
        app.open_menu(of.id(), At::Key(of.id().into(), Side::Bottom));
    }
}

/// Shuts a menu its turn has just locked, whose rows would take the very pick
/// the lock refuses.
pub fn close_locked(app: &mut App) -> bool {
    let id = For::Composer.id();
    let shut = app.menu(id).is_some() && app.store.locked(Control::Model);
    if shut {
        app.menu = None;
    }
    shut
}

fn menu(app: &App, of: &For, bound: &Binding) {
    let id = of.id();
    let Some(open) = app.menu(id) else { return };
    let look = app.look();
    let mut entries: Vec<Entry<App>> = vec![Entry::El(head(app, of, bound))];
    let stars = shortlist::stars(app, bound.harness);
    let blank = provider::blanked(app, of);
    let listed = match blank {
        true => Vec::new(),
        false => shortlist::shortlist(bound.models, &stars, &bound.model),
    };
    if listed.is_empty() {
        let why = match (bound.loading || blank, bound.models.is_empty()) {
            (true, _) => "Loading models…",
            (_, true) => "No models available",
            _ => "No models shortlisted yet",
        };
        entries.push(Entry::El(quiet(look, why).py(6.0)));
    } else {
        // A heading says something only where two providers share the list.
        let groups = shortlist::by_provider(listed);
        let named = groups.len() > 1;
        for (provider, models) in groups {
            if named {
                entries.push(Entry::El(quiet(look, provider).pt(6.0).pb(2.0)));
            }
            entries.extend(models.into_iter().map(|m| model_row(app, of, bound, m).into()));
        }
    }
    entries.extend(fast_rows(app, of, bound));
    entries.push(shortlist_row(look, of).into());
    app.float(|layer| {
        Menu::new(format!("{id}/menu"), open.at.clone(), entries)
            .ui_text()
            .head_width()
            .min_width(MIN)
            .submenus(open.sub.clone(), |app: &mut App, sub| {
                if let Some(menu) = &mut app.menu {
                    menu.sub = sub;
                }
            })
            .build(look, layer, |app: &mut App, _: &mut Tx| app.menu = None);
    });
}

/// A line of the menu that is nothing to pick: `px-2 text-ui text-muted-foreground`.
fn quiet(look: &Look, words: impl Into<String>) -> El {
    let words = text(words.into()).font(type_::UI).color(look.c.muted_foreground);
    row().px(8.0).child(words)
}

/// [`quiet`] that runs over more than one line. The menu fits its rows to its
/// head, so a height read off their own width would be of a word a line.
fn note(look: &Look, of: &For, words: impl Into<String>) -> El {
    let head = rune::memo::layout_with(&head_key(of), |r| r[2]).unwrap_or(HEAD_MIN);
    let words = text(words.into()).font(type_::UI).color(look.c.muted_foreground);
    row().px(8.0).child(words.w(head - 16.0).wrap())
}

fn head_key(of: &For) -> String {
    format!("{}/head", of.id())
}

/// The moving part of a segmented control, which slides from one to the next.
pub fn thumb(look: &Look, at: usize) -> El {
    let e = el()
        .key("thumb")
        .absolute(0.0, 0.0)
        .size(24.0, 24.0)
        .radius(radius::SM)
        .fill(look.var("--surface-thumb"))
        .a11y_hidden()
        .offset(at as f32 * 24.0, 0.0)
        .animated_changes()
        .offset_motion(SLIDE);
    shadows(e, look.shadow("--shadow-button"))
}

/// Dimmed by opacity, not by colour: it is the one dial a mark in its own
/// colours answers to.
pub fn fades(e: El, on: bool) -> El {
    match on {
        true => e,
        false => e.group_opacity(0.55, 1.0).group_motion(FADE, FADE),
    }
}

/// The agents, and fx's providers or the chord that steps through them. Its
/// width is the menu's: it is the one thing in there that can't be cut.
fn head(app: &App, of: &For, bound: &Binding) -> El {
    let look = app.look();
    let mut agents = picker_agents(app, &bound.server);
    // An added agent this server no longer offers still shows where a task is on it.
    if !agents.contains(&bound.harness) && matches!(bound.harness, Harness::Acp(_)) {
        agents.push(bound.harness);
    }
    let at = agents.iter().position(|a| *a == bound.harness).unwrap_or_default();
    let marks = agents.into_iter().map(|agent| agent_button(app, of, bound, agent));
    let marks = row()
        .role("radiogroup")
        .label("Agent")
        .items_center()
        .child(thumb(look, at))
        .children(marks);
    let bar = row()
        .key(head_key(of))
        .mb(4.0)
        .padding(4.0)
        .items_center()
        .radius(radius::MD)
        .fill(look.var("--surface-well"))
        .child(marks);
    match bound.harness {
        Harness::Fx => bar.gap(4.0).child(provider::control(app, of, bound)),
        _ => {
            let keys = shortcut_keys(look, &hint(app, &[Shortcut::HarnessNext]));
            let keys = keys.map(|keys| row().shrink_by(0.0).pl(10.0).pr(2.0).child(keys));
            bar.child(ui_base::kit::grow()).children(keys)
        }
    }
}

fn agent_button(app: &App, of: &For, bound: &Binding, agent: Harness) -> El {
    let look = app.look();
    let label = agent_label(app, agent);
    let held = app.store.agents_on(&bound.server).unwrap_or_default();
    // Read as missing only where the server said so: silence marks nothing.
    let missing = held.iter().any(|a| a.harness == agent && !a.available);
    let signed_out = matches!(of, For::Bot(out) if out.contains(&agent));
    let on = agent == bound.harness;
    let well = look.var("--surface-well");
    let dot = el()
        .pin(None, Some(-1.0), Some(-1.0), None)
        .size(6.0, 6.0)
        .radius(3.0)
        .fill(look.c.destructive)
        .outline(1.0, 0.0, well)
        .a11y_hidden();
    let mark = agent_mark(app, agent, 14.0, look.var("--popover-foreground"));
    let face = el().size(24.0, 24.0).center().child(mark);
    let button = el()
        .key(format!("{}/agent/{}", of.id(), agent.wire_name()))
        .role("radio")
        .label(match (signed_out, missing) {
            (true, _) => format!("{label} (signed out)"),
            (_, true) => format!("{label} (not installed)"),
            _ => label.into(),
        })
        .checked(on)
        .size(24.0, 24.0)
        // The menu keeps the keys: its arrows walk the models, not the marks.
        .focusable(false)
        .hover_group_pointer()
        .child(fades(face.children((missing || signed_out).then_some(dot)), on));
    let button = if signed_out { button.help("Signed out") } else { button };
    // A move stops the child running the turn, so a busy task's waits.
    if !bound.is_new && bound.busy {
        return button.inert();
    }
    let of = of.clone();
    button.on_press(move |app: &mut App, tx: &mut Tx| of.set_harness(app, agent, tx))
}

fn check(look: &Look) -> El {
    let ink = look.var("--popover-foreground");
    icon(&lucide::CHECK, 14.0)
        .color(ink)
        .group_color(look.var("--accent-foreground"))
}

/// Pointing at a row opens its efforts, and pressing it picks the model and
/// leaves its effort alone.
fn model_row(app: &App, of: &For, bound: &Binding, model: &Model) -> Item<App> {
    let look = app.look();
    let on = model.id == bound.model;
    let mut item = Item::new(&model.label).id(model.id.as_str()).truncate();
    let picks = |effort: Option<Effort>| {
        let (of, id): (For, ModelId) = (of.clone(), model.id.clone());
        move |app: &mut App, tx: &mut Tx| of.set_model(app, id.clone(), effort, tx)
    };
    item = item.on_select(picks(None));
    if model.efforts.is_empty() {
        return if on { item.trail(check(look)) } else { item };
    }
    let now = bound.row_effort(model);
    if let Some(effort) = now {
        item = item.aside(effort_label(effort));
    }
    if on {
        item = item.mark(check(look));
    }
    let locked = bound.locked(Control::Effort);
    let mut levels: Vec<Entry<App>> = Vec::new();
    // The chord lives on the control it drives.
    let says = match locked {
        true => {
            let why = text("Can't change mid-turn").font(type_::UI);
            Some(why.color(look.c.muted_foreground))
        }
        false => shortcut_keys(look, &hint(app, &[Shortcut::EffortNext])),
    };
    levels.push(Entry::El(row().px(6.0).py(4.0).children(says)));
    levels.extend(model.efforts.iter().map(|&level| {
        let row = Item::new(effort_label(level))
            .disabled(locked)
            .on_select(picks(Some(level)));
        match now == Some(level) {
            true => row.trail(check(look)).into(),
            false => row.into(),
        }
    }));
    item.pointer().submenu(levels)
}

/// The switch, drawn only where the agent and the model both have a fast mode,
/// so it is never one that changes nothing.
fn fast_rows(app: &App, of: &For, bound: &Binding) -> Vec<Entry<App>> {
    let look = app.look();
    let mut rows = Vec::new();
    if offers_fast(bound.harness, bound.picked()) {
        let lit = look.var("--accent-foreground");
        let words = text("Fast mode")
            .font(type_::UI)
            .color(look.var("--popover-foreground"));
        let drawn = row()
            .gap(6.0)
            .px(6.0)
            .py(4.0)
            .items_center()
            .child(words.group_color(lit))
            .children(shortcut_keys_lit(look, &hint(app, &[Shortcut::ComposerFast]), lit))
            .child(ui_base::kit::grow())
            // A picture of the row's own state: thrown itself, it would go twice.
            .child(
                switch(look, "fast/track", "Fast mode", bound.fast)
                    .tab_index(-1)
                    .a11y_hidden()
                    .inert(),
            );
        let (whose, on) = (of.clone(), bound.fast);
        let item = Item::new("Fast mode")
            .checkbox(on)
            .drawn(drawn)
            .pointer()
            .disabled(bound.locked(Control::Fast))
            // One that vanished on the press would never show which way it went.
            .keep_open()
            .on_select(move |app: &mut App, tx: &mut Tx| whose.set_fast(app, !on, tx));
        rows.push(item.into());
        // Only while it is on, to explain a lit switch that changed nothing.
        if let Some(note) = bound.fast_note.filter(|_| on) {
            rows.push(Entry::El(self::note(look, of, note).pb(6.0)));
        }
    }
    // Where the switch went, for a reader used to it there.
    let retired = |m: &&Model| bound.harness == Harness::ClaudeCode && m.id.as_str().contains("opus-4-8");
    if let Some(model) = bound.picked().filter(retired) {
        let note = format!("Fast mode is retired on {}. Opus 5.5 has it.", model.label);
        rows.push(Entry::El(self::note(look, of, note).py(6.0)));
    }
    rows
}

fn shortlist_row(look: &Look, of: &For) -> Item<App> {
    let glyph = icon(&lucide::SLIDERS, 14.0)
        .color(look.c.muted_foreground)
        .group_color(look.var("--accent-foreground"));
    let id = of.id();
    Item::new("Shortlist models")
        // `gap-2`, where a row's own is 6.
        .lead(col().pr(2.0).child(glyph))
        .muted()
        .pointer()
        .on_select(move |app: &mut App, _: &mut Tx| {
            Library::open(app, id);
        })
}
