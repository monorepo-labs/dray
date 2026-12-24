//! `AttachProjectDialog.tsx`, drawn.

use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;

use rune::{Color, El, GrowthSpec, Icon, ScrollSpec, Span, TextStyle, Tx, col, el, icon, row, text};
use ui_base::dray_core::projects::GithubRepo;
use ui_base::icons::lucide;
use ui_base::kit::{self, At, Button, Dialog, Entry, Item, Menu, Size, Variant, spinner};
use ui_base::{App, fade, radius, type_};

use crate::attach::{self, Attach, PATH_FIELD, Refused, SERVERS};
use crate::{gh, servers};

/// `text-ui`'s line, which a repo's row has one or two of.
const LINE: f32 = type_::UI.line_height;

/// lucide's folder with `fill-current`, which its outline can't be given here.
static FOLDER: Icon = Icon::svg(
    "lucide-folder-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path></svg>"##,
);

pub fn float(app: &App) {
    let Some(a) = attach::state(app) else { return };
    let look = app.look();
    let place = servers::place(app, &a.server);

    let lead = "Pick a GitHub repository to clone into ";
    let said = format!("{lead}~/dray, or a folder already on {place}.");
    let shown = text(said.clone())
        .font(type_::UI)
        .color(look.c.muted_foreground)
        .spans([Span::new(lead.len(), lead.len() + "~/dray".len()).mono()])
        .selectable(true)
        .wrap();

    let body = match &a.refused {
        Some(Refused::Gh(missing)) => col().child(gh::pane(app, a, *missing)),
        refused => col().child(search(app, a)).child(list(app, a, refused.as_ref())),
    };
    let mut dialog = Dialog::new("attach", "Attach project")
        .width(512.0)
        .title_end(server_button(app, a))
        .described(said, shown)
        .child(body.h(288.0).gap(8.0));
    if let Some(failure) = &a.failure {
        dialog = dialog.child(
            text(failure.clone())
                .font(type_::UI)
                .color(look.c.destructive)
                .selectable(true)
                .wrap(),
        );
    }
    let dialog = dialog.child(footer(app, a, &place));
    app.float(|layer| dialog.build(look, layer, |app: &mut App, _: &mut Tx| attach::close(app)));
    server_menu(app, a);
}

/// Drawn only once a server is connected: with none there is no choice.
fn server_button(app: &App, a: &Attach) -> Option<El> {
    if servers::remotes(app).is_empty() {
        return None;
    }
    let look = app.look();
    let held = a.cloning.is_some();
    let normal = TextStyle {
        line_height: 20.0,
        ..TextStyle::new(12.8, 400.0)
    };
    let button = Button::new(SERVERS)
        .label(servers::name(app, &a.server))
        .variant(Variant::Outline)
        .size(Size::Sm)
        .font(normal)
        .trailing(icon(&lucide::CHEVRON_DOWN, 12.0).color(fade(look.c.foreground, 0.6)))
        .menu_open(app.menu(SERVERS).is_some())
        .disabled(held)
        .build(look)
        .gap(6.0);
    Some(if held {
        button
    } else {
        button.on_press(|app: &mut App, _: &mut Tx| app.open_menu(SERVERS, At::Key(SERVERS.into(), rune::Side::Bottom)))
    })
}

fn server_menu(app: &App, a: &Attach) {
    let Some(open) = app.menu(SERVERS) else { return };
    let ids = std::iter::once(None).chain(servers::remotes(app).iter().map(|r| Some(r.id.clone())));
    let entries: Vec<Entry<App>> = ids
        .map(|id| {
            Item::new(servers::name(app, &id))
                .checked(id == a.server)
                .on_select(move |app: &mut App, _: &mut Tx| attach::set_server(app, id.clone()))
                .into()
        })
        .collect();
    let menu = Menu::new("attach/servers", open.at.clone(), entries)
        .ui_text()
        .align_end();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn search(app: &App, a: &Attach) -> El {
    kit::input(app.look(), "attach/search", &a.query, "Search repositories", |field| {
        field
            .font(type_::UI)
            .autofocus()
            .on_edit(|app: &mut App| &mut attach::edit(app).query)
    })
}

fn list(app: &App, a: &Attach, refused: Option<&Refused>) -> El {
    let look = app.look();
    let c = &look.c;
    let note = |said: &str, ink: Color| {
        text(said.to_string())
            .font(type_::UI)
            .color(ink)
            .selectable(true)
            .padding(8.0)
            .wrap()
    };
    let shown = a.shown();
    let inside = match (refused, &a.repos) {
        (Some(Refused::Said(why)), _) => note(why, c.destructive),
        (_, None) => row()
            .padding(8.0)
            .gap(8.0)
            .items_center()
            .child(spinner(14.0, c.muted_foreground))
            .child(
                text("Reading your repositories…")
                    .font(type_::UI)
                    .color(c.muted_foreground),
            ),
        (_, Some(all)) if shown.is_empty() => {
            let said = if all.is_empty() {
                "No repositories."
            } else {
                "No repository matches."
            };
            note(said, c.muted_foreground)
        }
        _ => rows(app, shown),
    };
    // 4px past the rows each way, since a scroll box clips the selected row's shadow.
    col()
        .key("attach/repos")
        .scroll(ScrollSpec::default())
        .grow(1.0)
        .min_h(0.0)
        .ml(-4.0)
        .mr(-4.0)
        .padding(4.0)
        .child(inside)
}

fn rows(app: &App, shown: Vec<Rc<GithubRepo>>) -> El {
    let attached = Rc::new(attach::attached(app));
    let (repos, tall) = (shown.clone(), shown.clone());
    col()
        .key("rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown.len(),
            12.0 + 2.0 * LINE,
            move |_: &App, i| Cow::Owned(shown[i].slug.clone()),
            move |app: &App, i| repo_row(app, &repos[i], &attached),
        )
        .virtual_row_heights(move |app: &App, i| {
            let cloning = attach::state(app).is_some_and(|a| a.cloning.as_ref() == Some(&tall[i].slug));
            let lines = if cloning || described(&tall[i]) { 2.0 } else { 1.0 };
            12.0 + lines * LINE
        })
}

/// React draws no line for an empty description.
fn described(repo: &GithubRepo) -> bool {
    repo.description.as_deref().is_some_and(|d| !d.is_empty())
}

fn repo_row(app: &App, repo: &GithubRepo, attached: &HashSet<String>) -> El {
    let Some(a) = attach::state(app) else { return el() };
    let look = app.look();
    let c = &look.c;
    let here = repo.path.as_ref().is_some_and(|p| attached.contains(p));
    let mark = repo.path.as_ref().map(|_| if here { "Attached" } else { "Cloned" });
    let selected = !a.typing && a.picked.as_deref() == Some(repo.slug.as_str());
    let cloning = a.cloning.as_deref() == Some(repo.slug.as_str());
    // Already a project here: nothing for Attach to do.
    let disabled = a.cloning.is_some() || here;
    let quiet = |said: String| text(said).font(type_::UI).color(c.muted_foreground);

    let name = row()
        .gap(8.0)
        .items_center()
        .child(
            text(repo.slug.clone())
                .font(type_::UI)
                .color(look.var("--popover-foreground"))
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(mark.map(|m| quiet(m.into())));
    let under = if cloning {
        Some(if a.progress.is_empty() {
            "Cloning…".to_string()
        } else {
            a.progress.clone()
        })
    } else {
        repo.description.clone().filter(|d| !d.is_empty())
    };
    // A page reads a button by all the words in it.
    let said = [Some(repo.slug.as_str()), mark, under.as_deref()];
    let said = said.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let end = if cloning {
        spinner(14.0, c.muted_foreground)
    } else if selected {
        icon(&lucide::CHECK, 14.0).color(look.var("--popover-foreground"))
    } else {
        el()
    };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(name)
        .children(under.map(|u| quiet(u).truncate()));
    let accent = look.var("--accent");
    let mut e = row()
        .key(format!("attach/repo/{}", repo.slug))
        .role("button")
        .checked(selected)
        .label(said)
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .radius(radius::MD);
    if selected {
        e = e.fill(if look.dark { accent } else { Color::WHITE });
        if !look.dark {
            e = kit::shadows(e, look.shadow("--shadow-ring"));
        }
    } else if !disabled {
        // The dialog is a white card off glass, so only there is the lit row white.
        let lit = if look.glass && !look.dark { Color::WHITE } else { accent };
        e = e
            .hover_fill(fade(lit, 0.6))
            .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
            .hover_group();
        if !look.dark {
            e = e.child(hover_ring());
        }
    }
    e = e
        .child(words)
        // Held open on every row, so picking one moves no text.
        .child(el().size(14.0, 14.0).child(end));
    if disabled {
        e = e.disabled(true);
        return if cloning { e } else { e.dim(0.5) };
    }
    let slug = repo.slug.clone();
    e.cursor(rune::Cursor::Pointer)
        .no_focus_ring()
        .on_press(move |app: &mut App, _: &mut Tx| attach::pick(app, &slug))
}

/// The selected row's ring alone, so selecting only adds the lift.
fn hover_ring() -> El {
    let ring = |share: f32| rune::Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        color: Color::BLACK.alpha(share),
        inset: false,
    };
    // #0000000a and #0000000f.
    kit::shadows(el(), [ring(10.0 / 255.0), ring(15.0 / 255.0)])
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius::MD)
        .shadow_outside()
        .group_opacity(0.0, 1.0)
}

/// One row either way: the path field takes the place of the ways in beside it.
fn footer(app: &App, a: &Attach, place: &str) -> El {
    let look = app.look();
    let held = a.cloning.is_some();
    let local = a.server.is_none();
    let ghost = |key: &str, label: &str| Button::new(key).label(label).variant(Variant::Ghost).disabled(held);
    let press = |e: El, f: fn(&mut App, &mut Tx)| if held { e } else { e.on_press(f) };

    let mut line = row().gap(4.0).items_center();
    if a.typing {
        let hint = if local {
            "~/code/project".to_string()
        } else {
            format!("A folder on {place}, like ~/code/project")
        };
        let field = kit::input(look, "attach/path", &a.path, &hint, |field| {
            let field = field
                .key(PATH_FIELD)
                .font(type_::UI)
                .label(format!("Folder on {place}"))
                .disabled(held)
                .on_edit(|app: &mut App| &mut attach::edit(app).path);
            field.on_submit(|app: &mut App, _: &mut Tx| attach::submit(app))
        });
        line = line.child(field.grow(1.0).mr(4.0).dim(if held { 0.5 } else { 1.0 }));
    } else if local {
        let folder = ghost("attach/folder", "Select folder").icon(&FOLDER).icon_size(14.0);
        line = line.child(press(folder.build(look), |_, tx| attach::choose_folder(tx)));
    }
    let toggle = ghost("attach/typing", if a.typing { "Cancel" } else { "Enter path" });
    line = line.child(press(toggle.build(look), attach::toggle_typing));
    if !a.typing {
        line = line.child(kit::grow());
    }
    let ready = !held && a.ready();
    let go = Button::new("attach/go")
        .label(if held { "Cloning…" } else { "Attach" })
        .disabled(!ready)
        .build(look);
    line.child(if ready {
        go.on_press(|app: &mut App, _: &mut Tx| attach::submit(app))
    } else {
        go
    })
}
