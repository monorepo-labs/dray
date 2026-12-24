//! The titlebar's far end (`App.tsx`): Open in over the Files view, and the
//! button that opens the panel, which a task's pull request stands in for.

use dray_proto::is_scratch_path;
use rune::{Cursor, El, LoopSpec, Shadow, Side, Tx, icon, row, text};
use ui_base::dray_core::github::{PrChecksState, PrMark, PrMarkState};
use ui_base::icons::{dray, lucide};
use ui_base::kit::{self, Button, Size, Variant, shadows};
use ui_base::{Action, App, Page, PanelTab, Shortcut, View, keycaps, radius, type_};
use ui_open_with::{DIR_OPENER, FILE_OPENER, open_in_button};

use crate::{is_open, pick, tabs, toggle};

/// All of it. The issues and pulls pages have a panel only while a row is open,
/// and the other pages none.
pub fn end(app: &App) -> Option<El> {
    match app.nav.page {
        Page::Task => {
            let session = app.nav.session.as_deref()?;
            let button = match face(app, session) {
                Some(pr) => pull_button(app, pr),
                None => toggle_button(app).on_press(|app: &mut App| toggle(app)),
            };
            let end = row().gap(8.0).items_center().children(open_in(app, session));
            Some(end.child(button))
        }
        Page::Issues | Page::Pulls if app.nav.panel.is_some() => {
            let shut = |app: &mut App, tx: &mut Tx| app.act(Action::Panel(None), tx);
            Some(toggle_button(app).on_press(shut))
        }
        _ => None,
    }
}

/// Over the Files view alone: the file on screen, or the task's folder where
/// none is open.
fn open_in(app: &App, session: &str) -> Option<El> {
    if app.nav.view != View::Files {
        return None;
    }
    if let Some(file) = app.store.files.of(session).current() {
        return open_in_button(app, "titlebar", &file.path, &FILE_OPENER, file.line);
    }
    let cwd = &app.store.session(session)?.cwd;
    open_in_button(app, "titlebar", cwd, &DIR_OPENER, None)
}

fn toggle_button(app: &App) -> El {
    Button::new("panel-toggle")
        .name("Toggle panel")
        .icon(&dray::PANEL_RIGHT)
        .icon_size(18.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(app.look())
        .help("Toggle Panel")
        .help_keys(keycaps(app, Shortcut::PanelToggle))
        .help_side(Side::Left)
}

/// The pull request that stands in for the toggle, merged too. Off the sidebar's
/// mark, which its own poll keeps current. Several live ones keep the count, on
/// the panel's own tab.
pub fn face<'a>(app: &'a App, session: &str) -> Option<&'a PrMark> {
    let item = app.store.session(session)?;
    let tab = app.panel_tab(PanelTab::Pull, session)?;
    if tab.count.is_some() || tabs::bot(app, session).is_some() || is_scratch_path(&item.cwd) {
        return None;
    }
    // What the tab read is on the branch git reports; the index only remembers one.
    let read = ui_prs::prs(app, ui_prs::TASK_VIEW).prs.first();
    let branch = ui_prs::session_branch(item, read.map(|pr| pr.head_ref_name.as_str()));
    ui_prs::pr_for(app, &item.project_path, branch.as_deref())
}

/// `ItemTab` as the titlebar draws a pull request: its glyph and number, lit
/// while the panel is open.
fn pull_button(app: &App, pr: &PrMark) -> El {
    let look = app.look();
    let c = &look.c;
    let open = is_open(app);
    let label = format!("#{}", pr.number);
    let words = text(&label).font(type_::UI);
    let words = if open {
        words.color(c.foreground)
    } else {
        words.color(c.muted_foreground).group_color(c.foreground)
    };
    let tab = row()
        .key("panel-toggle")
        .role("tab")
        .label(label)
        .a11y_selected(open)
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Default)
        .hover_group()
        .child(glyph(app, pr))
        .child(words);
    let ring = Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: c.hairline,
        inset: false,
    };
    let tab = match open {
        true if look.dark => shadows(tab.fill(c.thumb), [ring]),
        true => shadows(
            tab.fill(c.thumb),
            look.shadow("--shadow-button").into_iter().chain([ring]),
        ),
        false => tab,
    };
    kit::focus_ring(look, tab)
        .help("Toggle panel")
        .help_keys(keycaps(app, Shortcut::PanelToggle))
        .help_side(Side::Bottom)
        .help_delay(0.7)
        .on_press(open_pull)
}

/// Opens the panel on the pull request, or shuts it.
pub fn open_pull(app: &mut App) {
    if !is_open(app) {
        pick(app, PanelTab::Pull);
    }
    toggle(app);
}

/// `PrStateIcon`, or the ring that turns while an open one's checks run.
fn glyph(app: &App, pr: &PrMark) -> El {
    let c = &app.look().c;
    let open = pr.state == PrMarkState::Open;
    if open && pr.checks_state == PrChecksState::Running {
        return icon(&lucide::CIRCLE_DASHED, 14.0)
            .icon_stroke_scale(0.75)
            .color(c.accent_command)
            .looping(LoopSpec::rotation(3.0))
            .role("img")
            .label("Checks running");
    }
    let (shape, ink, word) = match pr.state {
        PrMarkState::Merged => (&lucide::GIT_MERGE, c.accent_merged, "Merged"),
        _ if pr.is_draft => (&lucide::GIT_PULL_REQUEST_DRAFT, c.muted_foreground, "Draft"),
        _ => (&lucide::GIT_PULL_REQUEST, c.accent_add, "Open"),
    };
    let failing = open && pr.checks_state == PrChecksState::Failing;
    let word = if failing {
        format!("{word}, checks failing")
    } else {
        word.into()
    };
    icon(shape, 14.0)
        .color(if failing { c.destructive } else { ink })
        .role("img")
        .label(word)
}
