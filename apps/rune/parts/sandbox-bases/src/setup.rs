//! A project's base setup, drawn: env vars, how the base starts, runtime and
//! install, and each app's build and test.

use rune::{Cursor, El, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::cloud::{EnvEdit, parse_dotenv};
use ui_base::icons::lucide;
use ui_base::kit::{self, At, Button, Item, Look, Menu, Size, Variant, grow, menu_trigger};
use ui_base::{App, fade, radius, type_};
use ui_settings_rows::{CardRow, card, own_title};
use ui_signin::failure::failure_line;
use ui_vault::secret_field;

use crate::dialogs;
use crate::model;
use crate::page::{self, AppRow, EnvRow, Field, Page};
use crate::rows::{self, CHEVRON_DOWN, CHEVRON_LEFT, CHEVRON_UP, SPARK};
use crate::state::{self, Bases, bases, label};

const MASK: &str = "••••••••••••••••";

/// `text-lg font-semibold`.
const TITLE: TextStyle = TextStyle {
    line_height: 28.0,
    ..TextStyle::new(18.0, 600.0)
};

/// Changes the page there is, from a press.
fn on_page(f: impl Fn(&mut Page) + 'static) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |app: &mut App, _: &mut Tx| {
        if let Some(page) = &mut bases(app).page {
            f(page);
        }
    }
}

/// The whole tab, while a base's setup is open.
pub fn draw(app: &App) -> Option<El> {
    let held = app.part::<Bases>()?;
    let page = held.page.as_ref()?;
    let look = app.look();
    if let Some(edit) = &page.pasting {
        dialogs::paste_env(app, edit);
    }
    if let Some(log) = &page.log {
        dialogs::step_log(app, log);
    }
    own_title(true);
    let opened = page.opened;
    // Left by any other way than its own buttons, it goes, as the tab's state does.
    let gone = move |app: &mut App, _: &mut Tx| {
        if page::page_mut(app, opened).is_some() {
            let held = bases(app);
            held.page = None;
            held.watching = None;
        }
    };
    Some(
        col()
            .key(format!("bases/page/{opened}"))
            .w_full()
            .gap(16.0)
            .on_unmount(gone)
            .child(header(look, page, &label(app, &page.account)))
            .children(
                failure_line(app, "bases/page/failed", page.error.as_ref(), |_, _| {})
                    .map(|e| col().w_full().px(4.0).child(e)),
            )
            .child(environment(look, page))
            .child(commands(app, page))
            .child(apps(look, page)),
    )
}

fn header(look: &Look, page: &Page, provider: &str) -> El {
    let c = &look.c;
    let back = row()
        .key("bases/back")
        .role("button")
        .label("Sandboxes")
        .h(20.0)
        .gap(4.0)
        .items_center()
        .hover_group()
        .cursor(Cursor::Pointer)
        .child(
            icon(&CHEVRON_LEFT, 12.0)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        )
        .child(
            text("Sandboxes")
                .font(type_::UI)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        )
        .on_press(page::close);
    let name = page
        .checkout
        .clone()
        .unwrap_or_else(|| model::repo_name(&page.repo).into());
    let line: Vec<&str> = [page.repo.as_str(), page.branch.trim(), provider]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(name).font(TITLE).color(c.foreground).role("heading").truncate())
        .child(
            text(line.join(" · "))
                .font(type_::UI)
                .color(c.muted_foreground)
                .truncate(),
        );
    let button = |key: &str, label: &str, variant, build| {
        Button::new(format!("bases/{key}"))
            .label(label)
            .variant(variant)
            .disabled(page.held())
            .build(look)
            .on_press(move |app: &mut App| page::save(app, build))
    };
    col()
        .w_full()
        .gap(8.0)
        .child(row().w_full().child(kit::focus_ring(look, back)))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(words)
                .child(button("save", "Save", Variant::Outline, false))
                .child(button("build", "Build base", Variant::Default, true)),
        )
}

/// `Input` with `bg-card`: a card's own white in light, the field's veil in dark.
fn on_card(look: &Look, input: El) -> El {
    if look.dark { input } else { input.fill(look.c.card) }
}

fn ghost(look: &Look, key: &str, label: &str, glyph: &'static rune::Icon) -> El {
    Button::new(format!("bases/{key}"))
        .label(label)
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .build(look)
}

fn none(look: &Look) -> El {
    CardRow::new("None").dim(true).build(look)
}

fn environment(look: &Look, page: &Page) -> El {
    let paste = ghost(look, "paste", "Paste .env", &lucide::CLIPBOARD_LIST)
        .on_press(on_page(|p| p.pasting = Some(rune::TextEdit::default())));
    let add = ghost(look, "add-env", "Add", &lucide::PLUS).on_press(|app: &mut App, tx: &mut Tx| {
        let blank = EnvEdit {
            name: String::new(),
            value: Some(String::new()),
            ..EnvEdit::default()
        };
        let made = bases(app).page.as_mut().and_then(|p| p.add_env(vec![blank]));
        if let Some(id) = made {
            tx.focus_when_shown(format!("bases/env/{id}/name/text"), true);
        }
    });
    let list = if page.env.is_empty() {
        vec![none(look)]
    } else {
        page.env.iter().map(|v| env_row(look, page, v).h(48.0)).collect()
    };
    col()
        .w_full()
        .child(rows::heading(
            look,
            "Environment",
            Some(page.env.len().to_string()),
            vec![paste, add],
        ))
        .child(card(look, list))
}

pub fn add_pasted(app: &mut App) {
    let Some(page) = &mut bases(app).page else { return };
    if let Some(edit) = page.pasting.take() {
        page.add_env(parse_dotenv(&edit.text));
    }
}

fn env_row(look: &Look, page: &Page, var: &EnvRow) -> El {
    let c = &look.c;
    let id = var.id;
    let named = &var.name.text;
    let visible = var.saved && page.shown.contains(named);
    let name = if var.saved {
        text(named.clone())
            .font(type_::UI)
            .color(c.foreground)
            .truncate()
            .w(184.0)
    } else {
        let field = kit::input(look, &format!("bases/env/{id}/name"), &var.name, "", |e| {
            e.label("Name")
                .on_edit_opt(move |app: &mut App| Some(&mut bases(app).page.as_mut()?.var(id)?.name))
                .on_input_change(on_page(move |p| p.named_var(id)))
        });
        on_card(look, field).w(184.0)
    };
    let masked = if var.saved && !visible { MASK } else { "" };
    let said = if named.is_empty() { "Value" } else { named }.to_string();
    let value = kit::input(look, &format!("bases/env/{id}/value"), &var.value, masked, |e| {
        let field = e
            .label(said)
            .on_edit_opt(move |app: &mut App| Some(&mut bases(app).page.as_mut()?.var(id)?.value))
            .on_input_change(on_page(move |p| p.typed_var(id)));
        if var.saved && !visible {
            secret_field(&format!("bases/env/{id}/value/text"), field)
        } else {
            field
        }
    });
    let mut value = on_card(look, value).grow(1.0).min_w(0.0);
    if var.saved {
        let of = named.clone();
        let glyph = if visible { &lucide::EYE_OFF } else { &lucide::EYE };
        let eye = row()
            .key(format!("bases/env/{id}/eye"))
            .role("button")
            .label(if visible { "Hide" } else { "Show" })
            .h(32.0)
            .items_center()
            .hover_group()
            .cursor(Cursor::Pointer)
            // A press on it is a button's, not the field's.
            .preserve_focus_on_press(true)
            .child(icon(glyph, 14.0).color(c.muted_foreground).group_color(c.foreground))
            .on_press(move |app: &mut App| page::reveal(app, &of));
        value = value.pr(33.0).child(eye.pin(None, Some(0.0), Some(8.0), None));
    }
    let remove = Button::new(format!("bases/env/{id}/remove"))
        .name(format!("Remove {named}"))
        .icon(&lucide::TRASH2)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .rest_ink(fade(look.c.muted_foreground, 0.7))
        .build(look)
        .on_press(on_page(move |p| p.remove_var(id)));
    row()
        .key(format!("bases/env/{id}"))
        .w_full()
        .pl(12.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .child(name)
        .child(value)
        .child(remove)
}

/// `Field`: a command, with Detected at its end while it is still the one read off the checkout.
fn field(look: &Look, page: &Page, label: &str, which: Field, edit: &rune::TextEdit, mark: &str) -> El {
    let c = &look.c;
    let detected = page.detected.contains(mark);
    let key = match which {
        Field::Runtime => "bases/runtime".into(),
        Field::Install => "bases/install".into(),
        Field::Build(id) => format!("bases/app/{id}/build"),
        Field::Test(id) => format!("bases/app/{id}/test"),
    };
    let said = label.to_string();
    let input = kit::input(look, &key, edit, "", |e| {
        e.label(said)
            .on_edit_opt(move |app: &mut App| bases(app).page.as_mut()?.field(which))
            .on_input_change(on_page(move |p| p.typed(which)))
    });
    let mut input = on_card(look, input).grow(1.0).min_w(0.0);
    if detected {
        let font = TextStyle {
            line_height: 14.0,
            ..type_::TINY
        };
        let chip = row()
            .h(32.0)
            .gap(4.0)
            .items_center()
            .child(icon(&SPARK, 12.0).color(c.muted_foreground))
            .child(text("Detected").font(font).color(c.muted_foreground));
        input = input.pr(81.0).child(chip.pin(None, Some(0.0), Some(10.0), None));
    }
    named_row(look, label).child(input)
}

fn named_row(look: &Look, label: &str) -> El {
    row().w_full().h(48.0).px(12.0).gap(8.0).items_center().child(
        text(label.to_string())
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .w(56.0),
    )
}

fn commands(app: &App, page: &Page) -> El {
    let look = app.look();
    let c = &look.c;
    let word = |current: bool| if current { "Current" } else { "New" };
    let menu = "bases/from/menu";
    let open = app.menu(menu);
    let mut pick = kit::focus_ring(look, row())
        .key("bases/from")
        .role("button")
        .label(word(page.current))
        .expanded(open.is_some())
        .drawn_rect_into(&page.picker)
        .h(32.0)
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(radius::LG)
        .fill(c.card)
        .outline(1.0, 0.0, c.border)
        .child(text(word(page.current)).font(type_::UI).color(c.foreground))
        .child(grow())
        .child(icon(&CHEVRON_DOWN, 12.0).color(c.muted_foreground));
    pick = if page.has_base() {
        menu_trigger(pick, move |app: &mut App, _| {
            app.open_menu(menu, At::Key("bases/from".into(), Side::Bottom))
        })
    } else {
        pick.disabled(true)
    };
    if let Some(open) = open {
        let ink = look.var("--popover-foreground");
        let entry = |current: bool| {
            let item = Item::new(word(current)).on_select(on_page(move |p| p.current = current));
            if page.current == current {
                item.trail(icon(&lucide::CHECK, 14.0).color(ink)).into()
            } else {
                item.into()
            }
        };
        let menu = Menu::new(open.id.clone(), open.at.clone(), vec![entry(false), entry(true)])
            .width(page.picker.get()[2].max(240.0))
            .ui_text();
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
    let list = vec![
        named_row(look, "Base").child(pick).h(48.0),
        field(look, page, "Runtime", Field::Runtime, &page.runtime, "runtime").h(48.0),
        field(look, page, "Install", Field::Install, &page.install, "install").h(48.0),
    ];
    col()
        .w_full()
        .child(rows::heading(look, "Setup", None, Vec::new()))
        .child(card(look, list))
}

fn apps(look: &Look, page: &Page) -> El {
    let add = ghost(look, "add-app", "Add", &lucide::PLUS).on_press(|app: &mut App, tx: &mut Tx| {
        if let Some(page) = &mut bases(app).page {
            let id = page.add_app();
            tx.focus_when_shown(format!("bases/app/{id}/name/text"), true);
        }
    });
    let count = page.apps.len().to_string();
    let count = match page.workspace.as_deref().filter(|w| !w.is_empty()) {
        Some(workspace) => format!("{count} · {workspace}"),
        None => count,
    };
    let list = if page.apps.is_empty() {
        vec![none(look)]
    } else {
        page.apps.iter().map(|a| app_row(look, page, a)).collect()
    };
    col()
        .w_full()
        .child(rows::heading(look, "Apps", Some(count), vec![add]))
        .child(card(look, list))
}

fn app_row(look: &Look, page: &Page, at: &AppRow) -> El {
    let c = &look.c;
    let (id, app) = (at.id, &at.app);
    let open = page.open.contains(&app.path);
    let failed = page.failure(&app.path).filter(|f| !f.error.is_empty());
    let named = if app.name.is_empty() { "App" } else { &app.name };
    let switch = kit::switch(look, &format!("bases/app/{id}/on"), named, app.enabled);
    let mut line = row()
        .w_full()
        .h(48.0)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .child(switch.on_press(on_page(move |p| p.enable_app(id))));
    if app.name.is_empty() {
        let name = kit::input(look, &format!("bases/app/{id}/name"), &at.name, "Name", |e| {
            e.on_edit_opt(move |app: &mut App| Some(&mut bases(app).page.as_mut()?.app(id)?.name))
                .on_focus_change(move |app: &mut App, on: bool, _: &mut Tx| {
                    if let Some(page) = bases(app).page.as_mut().filter(|_| !on) {
                        page.name_app(id);
                    }
                })
        });
        line = line.child(on_card(look, name).h(28.0).w(128.0));
    } else {
        let ink = if app.enabled { c.foreground } else { c.muted_foreground };
        let path = if app.path == "." { "" } else { &app.path };
        line = line
            .child(text(app.name.clone()).font(type_::medium(type_::UI)).color(ink))
            .child(
                text(path.to_string())
                    .font(type_::UI)
                    .color(c.muted_foreground)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
    }
    line = line.child(grow());
    let small = |what: &str, label: &str| {
        Button::new(format!("bases/app/{id}/{what}"))
            .label(label)
            .variant(Variant::Outline)
            .size(Size::Sm)
    };
    if let Some(failed) = failed {
        line = line.child(text("Failed").font(type_::UI).color(c.destructive));
        if let Some(step) = failed.log.clone().filter(|l| !l.is_empty()) {
            let (account, repo) = (page.account.clone(), page.repo.clone());
            let title = format!("Build {} log", app.name);
            line = line.child(small("log", "Log").build(look).on_press(move |app: &mut App| {
                state::read_log(app, &account, &repo, &step, title.clone());
            }));
        }
        let fixing = page.fixing.as_ref() == Some(&app.path);
        let fix = small("fix", "Fix").disabled(fixing);
        let fix = if fixing {
            fix.leading(kit::spinner(16.0, c.foreground))
        } else {
            fix
        };
        line = line.child(fix.build(look).on_press(move |app: &mut App| page::fix(app, id)));
    } else if !open && app.enabled {
        let has = [(&app.build, "build"), (&app.test, "test")];
        let does: Vec<&str> = has
            .into_iter()
            .filter(|(cmd, _)| !cmd.is_empty())
            .map(|(_, name)| name)
            .collect();
        if !does.is_empty() {
            line = line.child(text(does.join(" · ")).font(type_::UI).color(c.muted_foreground));
        }
    }
    let path = app.path.clone();
    let chevron = if open { &CHEVRON_UP } else { &CHEVRON_DOWN };
    line = line.child(
        row()
            .key(format!("bases/app/{id}/open"))
            .role("button")
            .label(if open { "Collapse" } else { "Expand" })
            .expanded(open)
            .items_center()
            .hover_group()
            .cursor(Cursor::Pointer)
            .child(icon(chevron, 14.0).color(c.muted_foreground).group_color(c.foreground))
            .on_press(on_page(move |p| p.toggle_open(&path))),
    );
    let mut all = col().key(format!("bases/app/{id}")).w_full().child(line);
    if open {
        let mark = |what: &str| format!("{}:{what}", app.path);
        all = all
            .pb(4.0)
            .child(field(look, page, "Build", Field::Build(id), &at.build, &mark("build")))
            .child(field(look, page, "Test", Field::Test(id), &at.test, &mark("test")));
        if let Some(failed) = failed {
            let said = text(failed.error.clone())
                .font(type_::XS)
                .color(c.destructive)
                .wrap_anywhere();
            all = all.child(col().w_full().px(12.0).pt(4.0).pb(8.0).child(said));
        }
    }
    all
}
