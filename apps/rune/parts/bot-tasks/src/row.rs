//! One task's row: its face, its title, its pull request, and Merge once GitHub
//! says it can land.

use rune::{Color, Cursor, El, Key, Side, TextStyle, Tx, col, el, icon, row, text};
use ui_base::dray_core::github::{PrMark, PrMarkState};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::faces::{Face, Mood, Orb, OrbState};
use ui_base::icons::{self, checks_running, hero, lucide, machine_mark};
use ui_base::kit::{At, Button, Size, Variant, focus_ring, shadows};
use ui_base::{Action, App, fade, radius, type_};
use ui_prs::{MergeMethod, PrStatus, pr_status, ready_to_merge, tone_ink};

use crate::pr;
use crate::rails::{indent, rails};
use crate::{State, menu, merge_via, pr_of, state};
use ui_base::store::crew::CrewRow;
use ui_base::store::one_line;

/// `text-[12px]`, which keeps the row's own leading.
const SMALL: TextStyle = TextStyle {
    size: 12.0,
    features: "'tnum' 1",
    ..type_::UI
};

/// How long the pointer rests before a browser shows a `title`.
const TITLE_DELAY: f64 = 0.5;

/// A subtask's row, shorter than a task's.
pub const SUB: f32 = 28.0;

pub fn key(id: &str) -> String {
    format!("task/{id}")
}

/// What stands in a face's place while a task works.
pub fn working_orb(app: &App) -> El {
    in_place(Orb::new(OrbState::Working).label("Working").el(app.look()))
}

fn in_place(face: El) -> El {
    row().size(20.0, 20.0).center().child(face)
}

pub fn task(app: &App, r: &CrewRow, guides: &[bool], opens: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let id = r.item.session_id.clone();
    let pr = pr_of(app, r);
    let status = pr.map(pr_status);
    let sub = !guides.is_empty();
    let working = r.busy;
    // A subtask waits on its parent, so it says only whether it is working.
    let faced = !sub || working;
    let hovered = state(app).hovered.as_ref() == Some(&id);
    let menued = app.menu(&menu::id(&id)).is_some();
    let lit = hovered || menued || state(app).focused.as_ref() == Some(&id);

    let face = faced.then(|| {
        if working {
            return working_orb(app);
        }
        let face = if r.background {
            Orb::new(OrbState::Background)
                .label("Background tasks running")
                .el(look)
        } else {
            let mood = match (r.asking, r.unread) {
                (true, _) => Mood::Alive(0.5),
                (_, true) => Mood::Alive(0.0),
                _ => Mood::Idle,
            };
            Face::new(&id, None).size(20.0).mood(mood).el(look)
        };
        in_place(face)
    });
    let ink = match (r.asking && !sub, hovered) {
        (true, _) => asking_ink(app),
        (_, true) => c.foreground,
        _ => c.muted_foreground,
    };
    // Only for a PR merged elsewhere: merging from here settles already. Never
    // mid-turn, since settling kills the child.
    let settles = pr.is_some_and(|p| p.state == PrMarkState::Merged) && !r.busy;

    let line = row()
        .w_full()
        .h(if sub { SUB } else { 32.0 })
        .items_center()
        .gap(8.0)
        .children(face)
        .child(title(app, r, ink, lit, settles))
        .children(crate::machine(app, &id).and_then(|m| machine_mark(app.look(), &m.name)))
        .children(r.serving.first().map(|port| {
            let on: Vec<_> = r.serving.iter().map(|p| format!("localhost:{p}")).collect();
            text(format!(":{port}"))
                .key(format!("{}/port", key(&id)))
                .font(SMALL)
                .color(c.muted_foreground)
                .help(format!("Serving on {}", on.join(", ")))
                .help_delay(TITLE_DELAY)
        }))
        .children(
            status
                .filter(|s| !drawn(*s))
                .map(|s| text(s.label()).font(SMALL).color(tone_ink(look, s.tone()))),
        )
        .children(pr.zip(status).map(|(pr, status)| pr_button(app, &id, pr, status)))
        .children(
            pr.filter(|p| ready_to_merge(*p) == Some(true))
                .map(|pr| merge(app, r, pr)),
        );
    let ask = app.prefs.get("ade.fixAsks").and_then(|all| all.get(&id));
    let fixing = pr::fix_line(ask, pr, app.now).map(|line| {
        let line = text(line).font(type_::UI).color(fade(c.foreground, 0.5)).truncate();
        // Past the face and its gap.
        row()
            .w_full()
            .mt(-4.0)
            .pb(6.0)
            .pl(if faced { 28.0 } else { 0.0 })
            .child(line)
    });

    let label = if r.asking && !sub {
        format!("{}, waiting for you", one_line(&r.item.title))
    } else {
        one_line(&r.item.title)
    };
    let half = fade(c.muted, 0.5);
    let mid = if sub { SUB / 2.0 } else { 16.0 };
    let mut e = col()
        .key(key(&id))
        .role("button")
        .label(label)
        .w_full()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .pl(if sub { indent(guides.len()) } else { 8.0 })
        .pr(8.0)
        .fill(if menued { half } else { Color::TRANSPARENT })
        .hover_fill(half)
        .focus_ring(2.0, 0.0, c.ring)
        .children(rails(app, guides, opens, mid, if faced { 12.0 } else { 8.0 }))
        .child(line)
        .children(fixing);
    if r.item.aside {
        e = e.layer_opacity(0.5);
    }
    let (press, enter, focus, held, point) = (id.clone(), id.clone(), id.clone(), id.clone(), id);
    e.on_press(move |app: &mut App, tx: &mut Tx| {
        let id = press.clone();
        // ⌘-click switches to the task rather than opening its tab.
        let alone = tx.mods().cmd;
        app.act(Action::OpenTask { id, alone }, tx);
    })
    .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
        mark(&mut app.part_mut::<State>().hovered, &enter, on);
    })
    .on_focus_change(move |app: &mut App, on: bool, _: &mut Tx| {
        mark(&mut app.part_mut::<State>().on_row, &focus, on);
    })
    // Enter alone opens a row, where `on_press` takes Space too. On one of its
    // buttons Space is the button's.
    .on_key(move |app: &mut App, key: &rune::KeyEvent, _: &mut Tx| {
        state(app).on_row.as_ref() == Some(&held) && matches!(&key.key, Key::Text(t) if t == " ")
    })
    .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
        menu::open(app, &point, At::Point(at.x, at.y));
    })
}

/// Sets `slot` to `id`, or clears it where it is still `id`'s.
fn mark(slot: &mut Option<String>, id: &str, on: bool) {
    if on {
        *slot = Some(id.into());
    } else if slot.as_deref() == Some(id) {
        *slot = None;
    }
}

/// `--task-asking`, which only Default light sets.
fn asking_ink(app: &App) -> Color {
    let own = app.look().var("--task-asking");
    if own.a > 0.0 { own } else { app.look().c.accent_command }
}

/// States a row says without words: the glyph, its dot, its spinner or Merge do.
fn drawn(status: PrStatus) -> bool {
    matches!(
        status,
        PrStatus::Merged
            | PrStatus::Draft
            | PrStatus::ChecksFailing
            | PrStatus::ChecksRunning
            | PrStatus::Conflict
            | PrStatus::Ready
            | PrStatus::Unknown
    )
}

/// The title, and its two buttons over the tail of it. Room of their own would
/// push Merge along under the pointer on every hover.
fn title(app: &App, r: &CrewRow, ink: Color, lit: bool, settles: bool) -> El {
    let words = text(one_line(&r.item.title)).font(type_::UI).color(ink).truncate();
    let bar = row().grow(1.0).min_w(0.0).h_full().items_center();
    let words = if lit {
        // Clear for this far from the end, then 24px of fade.
        let clear = if settles { 52.0 } else { 26.0 };
        row()
            .grow(1.0)
            .min_w(0.0)
            .mr(clear)
            .clip_fade_x_linear(0.0, 24.0)
            .child(row().w_full().mr(-clear).child(words))
    } else {
        words
    };
    bar.child(words).child(buttons(app, &r.item.session_id, lit, settles))
}

/// Drawn clear while the row is not lit, so the keyboard still reaches them.
fn buttons(app: &App, id: &str, lit: bool, settles: bool) -> El {
    let look = app.look();
    let button = |name: &str, icon| {
        Button::new(format!("{}/{name}", key(id)))
            .name(name)
            .icon(icon)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
            .muted()
    };
    let (about, anchor) = (id.to_string(), format!("{}/More", key(id)));
    let more = button("More", &lucide::ELLIPSIS)
        .build(look)
        .on_press(move |_: &mut App, tx: &mut Tx| {
            let about = about.clone();
            tx.read_layout(anchor.clone(), move |app: &mut App, rect, _| {
                if let Some([x, y, _, h]) = rect {
                    menu::open(app, &about, At::Point(x, y + h + 4.0));
                }
            });
        });
    let (id, focus) = (id.to_string(), id.to_string());
    let settle = settles.then(|| {
        button("Settle", &lucide::CHECK)
            .build(look)
            .help("Settle")
            .help_side(Side::Bottom)
            .help_delay(0.6)
            .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Settle(id.clone()), tx))
    });
    row()
        .gap(2.0)
        .items_center()
        .child(more)
        .children(settle)
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .layer_opacity(if lit { 1.0 } else { 0.0 })
        .on_focus_within_change(move |app: &mut App, on: bool, tx: &mut Tx| {
            let on = on && tx.focus_visible();
            mark(&mut app.part_mut::<State>().focused, &focus, on);
        })
}

/// The pull request's mark and number, which open it.
fn pr_button(app: &App, id: &str, pr: &PrMark, status: PrStatus) -> El {
    let look = app.look();
    let c = &look.c;
    let conflict = status == PrStatus::Conflict;
    let glyph = if status == PrStatus::ChecksRunning {
        checks_running(look, 14.0)
    } else {
        icons::PrMark::of(pr).icon(look, 14.0, 1.5)
    };
    let ring = rune::Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: look.var("--sidebar"),
        inset: false,
    };
    let dot = conflict.then(|| {
        shadows(el(), [ring])
            .size(6.0, 6.0)
            .radius(3.0)
            .fill(c.destructive)
            .pin(None, Some(-2.0), Some(0.0), None)
    });
    let number = text(format!("#{}", pr.number))
        .font(SMALL)
        .color(c.muted_foreground)
        .group_color(c.foreground);
    let (label, help) = if conflict {
        (
            format!("Pull request #{}, conflicts", pr.number),
            "Conflicts".to_string(),
        )
    } else {
        let says = format!("Pull request #{} · {}", pr.number, status.label().to_lowercase());
        (says.clone(), says)
    };
    let e = row()
        .key(format!("{}/pr", key(id)))
        .role("link")
        .label(label)
        .items_center()
        .gap(4.0)
        .px(2.0)
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(row().size(14.0, 14.0).child(glyph).children(dot))
        .child(number)
        .help(help)
        .help_side(Side::Bottom)
        .help_delay(if conflict { 0.0 } else { TITLE_DELAY });
    let url = pr.url.clone();
    focus_ring(look, e).on_press(move |app: &mut App, tx: &mut Tx| {
        if url.is_empty() {
            return;
        }
        // ⌘-click is the system's browser; a click is the task's own.
        if tx.mods().cmd {
            if tx.open_url(&url).is_err() {
                log::warn!("could not open a pull request");
            }
        } else {
            app.act(Action::OpenUrl(url.clone()), tx);
        }
    })
}

/// Merge, or why it is held back: the task's machine is down and this one
/// cannot merge for it.
fn merge(app: &App, r: &CrewRow, pr: &PrMark) -> El {
    let id = r.item.session_id.clone();
    let via = merge_via(app, &id, pr);
    if let Some(why) = via.as_ref().and_then(|via| ui_prs::merge_block(app, via)) {
        return row()
            .key(format!("{}/blocked", key(&id)))
            .role("img")
            .label(why.clone())
            .px(4.0)
            .child(icon(&hero::SIGNAL_SLASH, 14.0).color(app.look().c.muted_foreground))
            .help(why)
            .help_delay(TITLE_DELAY);
    }
    // Another pull request on the branch is another merge.
    let run = format!("merge/{id}#{}", pr.number);
    let what = Landing {
        run: run.clone(),
        task: r.item.clone(),
        cwd: match &via {
            Some(via) => ui_prs::slug_key(&via.slug),
            None => r.item.project_path.clone(),
        },
        number: pr.number,
        // Settling would stop its turn.
        settles: !r.busy,
    };
    ui_prs::merge_control(app, &run, pr.squash_on_merge, false, false, move |app, method, _| {
        let what = what.clone();
        match via.clone() {
            None => land(app, what, method),
            // Its `gh` may be somebody else's since the button was drawn.
            Some(via) => ui_prs::confirm_merge(app, via, move |app, answer, _| match answer {
                Ok(()) => land(app, what, method),
                Err(why) => ui_prs::merge_done(app, &what.run, Err(why)),
            }),
        }
    })
}

/// A merge the reader confirmed, as its row was when they did.
#[derive(Clone)]
struct Landing {
    run: String,
    task: SessionIndexItem,
    /// The repo's root, a task's worktree being gone already, or its name.
    cwd: String,
    number: u64,
    settles: bool,
}

fn land(app: &mut App, what: Landing, method: MergeMethod) {
    let cwd = what.cwd.clone();
    ui_prs::merge(app, &cwd, what.number, method, move |app, answer, _| match answer {
        Ok(()) if what.settles => app.settle_merged(&what.task, move |app| {
            ui_prs::merge_done(app, &what.run, Ok(()));
        }),
        answer => ui_prs::merge_done(app, &what.run, answer),
    });
}

/// Keeps asked whether this machine may merge for the tasks under `id` whose own is down.
pub fn watch_merges(app: &mut App, id: &str) {
    if app.machines.servers.list.is_empty() {
        return;
    }
    let merges = app
        .store
        .crew_of(id)
        .iter()
        .filter_map(|r| {
            let pr = pr_of(app, r).filter(|pr| ready_to_merge(*pr) == Some(true))?;
            merge_via(app, &r.item.session_id, pr)
        })
        .collect();
    ui_prs::watch_merges(app, merges);
}
