//! `./snap kit`: menus, the picker, lists, drag to reorder, confetti, and every
//! control from `kit/controls.rs`.
//!
//! Each scene is live, so `--script` can hover, click and drag in it.

use ui_base::faces::{Avatar, Mood, bot_face};
use ui_base::icons::lucide;
use ui_base::kit::{
    At, Axis, ChipTask, Drags, Entry, Folds, Item, ListGroup, Look, Menu, Paper, PickOption, Picker, PickerGroup,
    PickerRow, Reorder, Repo, RepoMenu, list_row, menu_trigger, opens_menu, page_search, pick_target, pick_target_menu,
    rail_pop, rail_trigger, task_chip, task_chip_menu,
};
use ui_base::rune::{Color, El, Shape, Side, TextEdit, Tx, canvas, col, el, icon, row, text};
use ui_base::theme::{radius, type_};
use ui_base::{App, snapshot};

#[path = "kit/controls.rs"]
mod controls;

#[derive(Default)]
struct Demo {
    active: usize,
    folds: Folds,
    empty: TextEdit,
    query: TextEdit,
    picked: Option<String>,
    tabs: Order,
    rows: Order,
}

/// A list and its drag, moved at once: nothing here waits on a server.
#[derive(Default)]
struct Order {
    names: Vec<&'static str>,
    drag: Reorder,
}

impl Order {
    fn new(axis: Axis, names: &[&'static str]) -> Order {
        Order {
            names: names.to_vec(),
            drag: Reorder::new(axis),
        }
    }

    fn put(&mut self, key: &str, to: usize) {
        let from = self.names.iter().position(|n| *n == key).expect("a name it has");
        let name = self.names.remove(from);
        self.names.insert(to, name);
    }
}

fn demo(app: &App) -> &Demo {
    app.part().expect("the scene set it")
}

fn mine(app: &mut App) -> &mut Demo {
    app.part_mut()
}

fn shut(app: &mut App, _: &mut Tx) {
    app.menu = None;
}

fn opener(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
    move |app, _| match app.menu(id) {
        Some(_) => app.menu = None,
        None => app.open_menu(id, At::Key(id.into(), Side::Bottom)),
    }
}

/// What a page is drawn on.
fn page(app: &App) -> El {
    col().w_full().h_full().fill(app.look().c.background)
}

fn face(look: &Look, seed: &str) -> El {
    bot_face(look, &Avatar::seeded(seed), 14.0, Mood::default())
}

// Menus

fn button(app: &App, id: &'static str) -> El {
    let c = &app.look().c;
    let button = row()
        .key(id)
        .role("button")
        .focusable(true)
        .size(160.0, 32.0)
        .center()
        .radius(radius::LG)
        .border(1.0, c.border)
        .child(text("Open menu").font(type_::UI).color(c.foreground));
    menu_trigger(button, opener(id))
}

fn entries() -> Vec<Entry<App>> {
    let depth = Item::new("Deeper").submenu(vec![Item::new("The last one").into()]);
    vec![
        Entry::Label("Session".into()),
        Item::new("Fork")
            .icon(&lucide::GIT_BRANCH)
            .submenu(vec![
                Item::new("Fork in new worktree").hint("1").into(),
                Item::new("Fork here").hint("2").into(),
                depth.into(),
            ])
            .into(),
        Item::new("Pin").icon(&lucide::PIN).hint("⌘P").into(),
        Item::new("Set aside").icon(&lucide::ARROW_DOWN).disabled(true).into(),
        Entry::Separator,
        Item::new("Show settled").checkbox(true).into(),
        Item::new("Group by project").checkbox(false).into(),
        Entry::Separator,
        Item::new("Delete").icon(&lucide::TRASH2).danger().keep_open().into(),
    ]
}

/// What React's context menu has: no label, line or checkbox.
fn context_entries() -> Vec<Entry<App>> {
    entries()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| ![0, 4, 5, 6, 7].contains(i))
        .map(|(_, e)| e)
        .collect()
}

fn menus(app: &App) -> El {
    let look = app.look();
    if let Some(open) = app.menu.as_ref() {
        let entries = match open.at {
            At::Point(..) => context_entries(),
            _ => entries(),
        };
        let menu = Menu::new("menu", open.at.clone(), entries).submenus(open.sub.clone(), |app: &mut App, sub| {
            if let Some(open) = &mut app.menu {
                open.sub = sub;
            }
        });
        app.float(|layer| menu.build(look, layer, shut));
    }
    page(app).padding(24.0).child(button(app, "more"))
}

// The picker

const COMMANDS: [(&str, &str); 10] = [
    ("compact", "Clear conversation history but keep a summary in context"),
    ("review", "Review a pull request"),
    ("security-review", "Complete a security review of the pending changes"),
    ("init", "Initialize a new CLAUDE.md file with codebase documentation"),
    ("cost", "Show the total cost and duration of the current session"),
    ("context", "Visualize current context usage as a colored grid"),
    ("pr-comments", "Get comments from a GitHub pull request"),
    ("release-notes", "View release notes"),
    ("todos", "List current todo items"),
    ("usage", "Show plan usage limits"),
];

fn commands(look: &Look) -> Vec<PickerGroup> {
    let row = |(name, says): &(&str, &str)| PickerRow {
        key: name.to_string(),
        content: vec![
            text(format!("/{name}")).font(type_::UI).color(look.c.foreground),
            text(*says)
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        ],
    };
    vec![
        PickerGroup {
            label: Some("Recent".into()),
            rows: COMMANDS[..2].iter().map(row).collect(),
        },
        PickerGroup {
            label: None,
            rows: COMMANDS[2..].iter().map(row).collect(),
        },
    ]
}

fn composer(app: &App, bare: bool, picker: Picker<App>) -> El {
    let look = app.look();
    let card = col()
        .key("card")
        .w(560.0)
        .h(80.0)
        .padding(12.0)
        .radius(radius::XL)
        .child(text("/").font(type_::PROMPT).color(look.c.foreground));
    let card = match bare {
        true => card,
        false => card.fill(look.c.card).border(1.0, look.c.border),
    };
    let picker = picker
        .bare(bare)
        .on_hover(|app: &mut App, i, _| mine(app).active = i)
        .on_pick(|app: &mut App, i, _, _| mine(app).active = i);
    app.float(|layer| picker.build(look, layer, "card"));
    page(app)
        .padding(20.0)
        .child(if bare { el() } else { ui_base::kit::grow() })
        .child(card)
}

fn picker(app: &App) -> El {
    let commands = commands(app.look());
    composer(
        app,
        false,
        Picker::new("picker", "Commands", commands, demo(app).active),
    )
}

fn picker_bare(app: &App) -> El {
    let commands = commands(app.look());
    composer(
        app,
        true,
        Picker::new("picker", "Commands", commands, demo(app).active).keep_open_hint(true),
    )
}

fn picker_loading(app: &App) -> El {
    composer(app, false, Picker::new("picker", "Issues", Vec::new(), 0).loading(true))
}

fn picker_empty(app: &App) -> El {
    let note = Some("No commands here".to_string());
    composer(
        app,
        false,
        Picker::new("picker", "Commands", Vec::new(), 0).empty_note(note),
    )
}

// Lists

fn repos() -> Vec<Repo> {
    [
        "monorepo-labs/dray",
        "monorepo-labs/dray-plugins",
        "octocat/hello-world",
    ]
    .map(|id| Repo {
        id: id.into(),
        name: id.into(),
    })
    .into()
}

fn repo_menu(key: &str, repo: Option<String>) -> RepoMenu {
    RepoMenu::new(key, repo, repos(), "Choose a repository").any("All repositories")
}

fn group(app: &App, key: &str, name: &str, count: Option<usize>, collapsed: bool, last: bool) -> El {
    let look = app.look();
    let rows = || {
        col().children((0..2).map(|i| {
            list_row(look, format!("{key}/{i}"), i == 1).px(12.0).child(
                text(format!("Row {i} of {name}"))
                    .font(type_::UI)
                    .color(look.c.foreground),
            )
        }))
    };
    ListGroup::new(key, name)
        .icon(icon(&lucide::GIT_BRANCH, 14.0).color(look.c.primary))
        .count(count)
        .collapsed(collapsed)
        .last(last)
        .build(
            look,
            &demo(app).folds,
            |app: &mut App| &mut mine(app).folds,
            |_, _| (),
            rows,
        )
}

fn task(look: &Look, title: &str, bot: Option<&str>, archived: bool) -> ChipTask {
    ChipTask {
        session: title.into(),
        title: title.into(),
        archived,
        bot: bot.map(|name| (name.to_string(), face(look, name))),
    }
}

fn tasks(look: &Look) -> Vec<ChipTask> {
    vec![
        task(
            look,
            "Fix the flaky reorder test on the tab strip and the sidebar",
            Some("Scout"),
            false,
        ),
        task(look, "Port the kit", None, false),
        task(look, "Look into the crash", None, true),
    ]
}

fn lists(app: &App) -> El {
    let (look, demo) = (app.look(), demo(app));
    let caps = ["Ctrl", "Shift", "F"].map(String::from);
    let search = |key: &str, edit: &TextEdit, at: fn(&mut App) -> &mut TextEdit| {
        page_search(look, key, edit, "Search issues", &caps, at, |_: &mut App, _| ())
    };
    let pills = row()
        .gap(8.0)
        .px(12.0)
        .children(
            repo_menu("repo", Some(demo.picked.clone().unwrap_or("monorepo-labs/dray".into()))).trigger(
                look,
                app.menu("repo").is_some(),
                opener("repo"),
            ),
        )
        .children(
            repo_menu("no-repo", None)
                .gitlab(true)
                .trigger(look, false, |_: &mut App, _: &mut Tx| ()),
        );
    let chip = |key: &str, task: ChipTask, count| task_chip(look, key, Some(task), count);
    let chips = row()
        .gap(8.0)
        .px(12.0)
        .children(chip("one", task(look, "Port the kit", None, false), 1))
        .children(chip("bot", task(look, "Port the kit", Some("Scout"), false), 1))
        .children(
            chip("many", task(look, "Port the kit", Some("Scout"), false), 3)
                .map(|e| opens_menu(e, app.menu("many").is_some(), opener("many"))),
        );
    if app.menu("repo").is_some() {
        let menu = repo_menu("repo", Some("monorepo-labs/dray".into()));
        app.float(|layer| {
            menu.menu(
                look,
                layer,
                |app: &mut App, id, _| mine(app).picked = id.map(str::to_owned),
                shut,
            );
        });
    }
    if app.menu("many").is_some() {
        app.float(|layer| task_chip_menu(look, layer, "many", tasks(look), |_: &mut App, _, _| (), shut));
    }
    if app.menu("target").is_some() {
        let options = tasks(look).into_iter().map(|task| PickOption {
            face: match task.bot {
                Some((_, face)) => face,
                None => el().size(14.0, 14.0),
            },
            session: task.session,
            title: task.title,
        });
        app.float(|layer| {
            pick_target_menu(
                look,
                layer,
                "target",
                options.collect(),
                "Port the kit",
                |_: &mut App, _, _| (),
                shut,
            );
        });
    }
    let target = pick_target(
        look,
        "target",
        face(look, "Scout"),
        "Fix the flaky reorder test on the tab strip and the sidebar",
        app.menu("target").is_some(),
        opener("target"),
    );
    page(app)
        .child(search("empty", &demo.empty, |app| &mut mine(app).empty))
        .child(search("query", &demo.query, |app| &mut mine(app).query))
        .child(pills)
        .child(chips.py(8.0))
        .child(col().w(300.0).child(target))
        .child(group(app, "progress", "In progress", Some(12), false, false))
        .child(group(app, "todo", "Todo", Some(3), false, false))
        .child(group(app, "done", "Done", None, true, true))
}

// Drag to reorder

fn tab(look: &Look, name: &str, on: bool) -> El {
    row()
        .key(format!("tab/{name}"))
        .role("tab")
        .focusable(true)
        .px(10.0)
        .py(4.0)
        .radius(radius::MD)
        .fill(if on { look.sidebar_selected() } else { look.c.card })
        .child(text(name).font(type_::UI).color(look.c.foreground))
        .on_press(|_: &mut App, _: &mut Tx| ())
}

fn drag(app: &App) -> El {
    let (look, demo) = (app.look(), demo(app));
    let keys = |order: &Order| order.names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let tabs = Drags::new(
        "tabs",
        keys(&demo.tabs),
        |app: &mut App| &mut mine(app).tabs.drag,
        |app, _, to| {
            mine(app).tabs.put(to.key, to.to);
            false
        },
    );
    let rows = Drags::new(
        "rows",
        keys(&demo.rows),
        |app: &mut App| &mut mine(app).rows.drag,
        |app, _, to| {
            mine(app).rows.put(to.key, to.to);
            false
        },
    );
    let strip = demo
        .tabs
        .drag
        .list(row().key("tabs").w(320.0).gap(4.0).scroll_x())
        .children(demo.tabs.names.iter().enumerate().map(|(i, name)| {
            let held = demo.tabs.drag.dragging() == Some(i);
            demo.tabs.drag.item(i, name, tabs.grip(i, tab(look, name, held)))
        }));
    let list =
        demo.rows
            .drag
            .list(col().key("rows").w(240.0).gap(2.0))
            .children(demo.rows.names.iter().enumerate().map(|(i, name)| {
                let held = demo.rows.drag.dragging() == Some(i);
                let e = list_row(look, format!("row/{name}"), held)
                    .px(8.0)
                    .child(text(*name).font(type_::UI).color(look.c.foreground));
                demo.rows.drag.item(i, name, rows.grip(i, e))
            }));
    page(app).padding(20.0).gap(20.0).child(strip).child(list)
}

// The rail and the confetti

fn rail(app: &App) -> El {
    let look = app.look();
    if app.menu("rail").is_some() {
        let card = col()
            .w(220.0)
            .padding(12.0)
            .gap(4.0)
            .radius(radius::XL)
            .fill(look.c.popover)
            .border(1.0, look.c.border)
            .border_layout()
            .child(
                text("Update ready")
                    .font(type_::medium(type_::UI))
                    .color(look.c.foreground),
            )
            .child(
                text("Restart to finish.")
                    .font(type_::UI)
                    .color(look.c.muted_foreground),
            );
        app.float(|layer| rail_pop(layer, "rail", card, shut));
    }
    let trigger = row()
        .key("rail")
        .role("button")
        .focusable(true)
        .size(28.0, 28.0)
        .center()
        .radius(radius::MD)
        .hover_fill(look.sidebar_selected())
        .child(icon(&lucide::DOWNLOAD, 16.0).color(look.c.muted_foreground))
        .on_press(opener("rail"));
    let rail = col()
        .w(44.0)
        .h_full()
        .padding(8.0)
        .child(ui_base::kit::grow())
        .child(rail_trigger(trigger, "Update ready", app.menu("rail").is_some()));
    page(app).child(rail)
}

fn paper(_: &App) -> El {
    let burst = |frames: usize| {
        let mut paper = Paper::default();
        paper.burst([120.0, 200.0], 7);
        for _ in 0..frames {
            paper.step(320.0);
        }
        canvas(
            paper
                .draw(Shape::new().rect([0.0; 4], Color::TRANSPARENT))
                .view_box(240.0, 320.0),
        )
        .size(240.0, 320.0)
    };
    row().children([2, 12, 30, 60].map(burst))
}

fn main() {
    let lists: &[snapshot::Scene] = &[
        ("menu", |app| {
            app.stage((420.0, 320.0), menus);
            app.open_menu("more", At::Key("more".into(), Side::Bottom));
            if let Some(open) = &mut app.menu {
                open.sub = Some("Fork".into());
            }
        }),
        ("context-menu", |app| {
            app.stage((420.0, 320.0), menus);
            app.open_menu("context", At::Point(60.0, 30.0));
        }),
        ("picker", |app| {
            mine(app).active = 1;
            app.stage((600.0, 400.0), picker);
        }),
        ("picker-scrolled", |app| {
            mine(app).active = 8;
            app.stage((600.0, 400.0), picker);
        }),
        ("picker-bare", |app| {
            mine(app).active = 0;
            app.stage((600.0, 400.0), picker_bare);
        }),
        ("picker-loading", |app| app.stage((600.0, 260.0), picker_loading)),
        ("picker-empty", |app| app.stage((600.0, 200.0), picker_empty)),
        ("lists", |app| {
            mine(app).query.replace_text("reorder");
            app.stage((560.0, 560.0), lists);
        }),
        ("repo-menu", |app| {
            mine(app);
            app.stage((560.0, 420.0), lists);
            app.open_menu("repo", At::Key("repo".into(), Side::Bottom));
        }),
        ("pick-target", |app| {
            mine(app);
            app.stage((560.0, 420.0), lists);
            app.open_menu("target", At::Key("target".into(), Side::Bottom));
        }),
        ("task-chip", |app| {
            mine(app);
            app.stage((560.0, 420.0), lists);
            app.open_menu("many", At::Key("many".into(), Side::Bottom));
        }),
        ("drag", |app| {
            let tabs = ["Chat", "Diff", "Files", "Terminal", "Browser", "Pull request", "Issue"];
            mine(app).tabs = Order::new(Axis::X, &tabs);
            mine(app).rows = Order::new(Axis::Y, &["Scout", "Fixer", "Reviewer", "Writer"]);
            app.stage((400.0, 220.0), drag);
        }),
        ("rail", |app| {
            app.stage((320.0, 200.0), rail);
            app.open_menu("rail", At::Key("rail".into(), Side::Right));
        }),
        ("confetti", |app| app.stage((960.0, 320.0), paper)),
    ];
    snapshot::run([lists, controls::SCENES].concat().leak());
}
