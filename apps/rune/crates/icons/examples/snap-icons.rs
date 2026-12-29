//! `./snap icons`: every mark in every state, on the page and on a hovered row.

use rune::{Color, El, col, el, icon, row, text};
use ui_base::dray_core::github::PrChecksState as Checks;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::issues::IssueTracker as Tracker;
use ui_base::theme::{Theme, radius, type_};
use ui_base::{App, faces, snapshot};
use ui_icons::*;

/// A one-colour registry icon, and a plugin's in colours of its own.
const REGISTRY: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxNiIgaGVpZ2h0PSIxNiIgdmlld0JveD0iMCAwIDE2IDE2IiBmaWxsPSJjdXJyZW50Q29sb3IiPjxwYXRoIGQ9Ik04IDEgMTUgMTVIMVpNOCA2IDUgMTNoNloiIGZpbGwtcnVsZT0iZXZlbm9kZCIvPjwvc3ZnPg==";
const PLUGIN: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAzMiAxNiI+PHJlY3Qgd2lkdGg9IjE2IiBoZWlnaHQ9IjE2IiByeD0iNCIgZmlsbD0iIzI1NjNlYiIvPjxjaXJjbGUgY3g9IjI0IiBjeT0iOCIgcj0iOCIgZmlsbD0iI2Y1OWUwYiIvPjwvc3ZnPg==";
const PHOTO: &str = include_str!("../fixtures/app-icon.txt");

/// One line: what it is, then the marks 20px apart.
fn line(look: &Theme, name: &str, marks: impl IntoIterator<Item = El>) -> El {
    row()
        .h(28.0)
        .px(12.0)
        .items_center()
        .gap(20.0)
        .child(
            row()
                .w(120.0)
                .shrink_by(0.0)
                .child(text(name).font(type_::UI).color(look.c.muted_foreground)),
        )
        .children(marks)
}

fn page(look: &Theme, lines: impl IntoIterator<Item = El>) -> El {
    col().size(760.0, 600.0).fill(look.c.card).py(8.0).children(lines)
}

fn hovered(look: &Theme, line: El) -> El {
    line.fill(look.c.secondary).radius(radius::MD)
}

fn marks(app: &App) -> El {
    let look = app.look();
    let (ink, quiet) = (look.c.foreground, look.c.muted_foreground);
    let agents = |ink, brand: bool| {
        Harness::ALL.map(|h| {
            let mark = AgentIcon::new(h);
            if brand { mark.brand() } else { mark }.el(16.0, ink)
        })
    };
    let added = Harness::Acp("goose");
    let kinds = ["mac", "linux", "windows", "boat", "cloud", "server"];
    let sandboxes = |size, ink| {
        ["boat", "instabox", "agent37", "e2b", "cubicle"]
            .map(|p| sandbox_icon(look, p, p, None, size, ink))
            .into_iter()
            .chain([sandbox_icon(look, "cubicle", "cubicle", Some(PLUGIN), size, ink)])
    };
    page(
        look,
        [
            line(look, "agents", agents(quiet, false)),
            hovered(look, line(look, "agents, on a row", agents(ink, false))),
            line(look, "agents, brand", agents(ink, true)),
            line(
                look,
                "added agents",
                [
                    AgentIcon::new(added).el(16.0, ink),
                    AgentIcon::new(added).added(Some("aider"), None).el(16.0, quiet),
                    AgentIcon::new(added).added(None, Some(REGISTRY)).el(16.0, ink),
                    AgentIcon::new(added).added(None, Some(REGISTRY)).el(16.0, quiet),
                ],
            ),
            line(
                look,
                "fx providers",
                ["codex", "grok", "gateway"].map(|p| icon(provider_glyph(p), 16.0).color(ink)),
            ),
            line(
                look,
                "trackers",
                [
                    Tracker::Linear,
                    Tracker::Github,
                    Tracker::Gitlab,
                    Tracker::Plugin("jira"),
                ]
                .map(|t| tracker_icon(t, None, None, 16.0, ink))
                .into_iter()
                .chain([tracker_icon(Tracker::Plugin("jira"), None, Some(PLUGIN), 16.0, ink)]),
            ),
            line(
                look,
                "server kinds",
                kinds.map(|k| icon(kind_glyph(Some(ServerKind::from_wire(k))), 16.0).color(ink)),
            ),
            line(
                look,
                "machines",
                [
                    icon(machine_glyph(true, None), 16.0).color(quiet),
                    icon(machine_glyph(false, Some(ServerKind::Boat)), 16.0).color(quiet),
                    icon(machine_glyph(false, None), 16.0).color(quiet),
                    machine_mark(look, "studio").unwrap(),
                ],
            ),
            line(look, "sandboxes", sandboxes(16.0, ink)),
            line(look, "sandboxes, large", sandboxes(24.0, quiet)),
            line(
                look,
                "apps",
                [app_icon(Some(PHOTO.trim()), 16.0, ink), app_icon(None, 16.0, quiet)],
            ),
            line(look, "subtasks", [faces::subtask_spinner(look)]),
        ],
    )
}

/// A set's glyphs, 21 to a line.
fn set(prefix: &str, ink: Color) -> Vec<El> {
    let of: Vec<_> = ALL.iter().filter(|i| i.name.starts_with(prefix)).collect();
    of.chunks(21)
        .map(|chunk| {
            row()
                .h(28.0)
                .px(12.0)
                .items_center()
                .gap(18.0)
                .children(chunk.iter().map(|i| icon(**i, 16.0).color(ink)))
        })
        .chain([el().h(8.0)])
        .collect()
}

fn dray_set(app: &App) -> El {
    let look = app.look();
    let plain = set("dray-", look.c.foreground);
    let on_row = set("dray-", look.c.muted_foreground)
        .into_iter()
        .map(|e| hovered(look, e));
    page(look, plain.into_iter().chain(on_row))
}

fn library(app: &App) -> El {
    let look = app.look();
    let lucide = set("lucide-", look.c.foreground);
    page(look, lucide.into_iter().chain(set("hero-", look.c.muted_foreground)))
}

fn prs(app: &App) -> El {
    let look = app.look();
    let icons = |checks, stroke| {
        [("OPEN", false), ("OPEN", true), ("MERGED", false), ("CLOSED", false)]
            .map(|(state, draft)| PrMark::new(state, draft, checks).icon(look, 14.0, stroke))
    };
    let words = |checks| {
        [("OPEN", false), ("OPEN", true), ("MERGED", false), ("CLOSED", false)]
            .map(|(state, draft)| PrMark::new(state, draft, checks).word(look, type_::UI))
    };
    page(
        look,
        [
            line(look, "pull requests", icons(None, 2.0)),
            line(look, "in the sidebar", icons(Some(Checks::Clear), 1.5)),
            line(look, "checks failing", icons(Some(Checks::Failing), 1.5)),
            line(look, "checks running", [checks_running(look, 14.0)]),
            line(look, "words", words(None)),
        ],
    )
}

fn file_icons(app: &App) -> El {
    const FILES: [&str; 36] = [
        "src/App.tsx",
        "a.ts",
        "b.js",
        "c.d.ts",
        "x.test.ts",
        "index.html",
        "README.md",
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "pnpm-lock.yaml",
        "tsconfig.json",
        "vite.config.ts",
        "Dockerfile",
        "Makefile",
        ".gitignore",
        ".env",
        "LICENSE",
        "main.rs",
        "lib.py",
        "go.mod",
        "Main.java",
        "a.swift",
        "b.kt",
        "c.vue",
        "d.svelte",
        "e.css",
        "f.scss",
        "g.sql",
        "h.sh",
        "i.yml",
        "l.png",
        "m.svg",
        "n.pdf",
        "noextension",
        "constructor",
    ];
    const DIRS: [&str; 18] = [
        "src",
        "dist",
        "node_modules",
        ".git",
        ".github",
        "components",
        "tests",
        "docs",
        "public",
        "assets",
        "lib",
        "unknown",
        ".vscode",
        "target",
        "scripts",
        "images",
        "config",
        "api",
    ];
    let look = app.look();
    let lines = |paths: &[&str], dir, size| -> Vec<El> {
        paths
            .chunks(18)
            .map(|chunk| {
                let icons = chunk.iter().map(|p| file_icon(p, dir, size));
                row().h(36.0).px(12.0).items_center().gap(20.0).children(icons)
            })
            .collect()
    };
    page(
        look,
        [
            lines(&FILES, false, 16.0),
            lines(&DIRS, true, 16.0),
            lines(&FILES, false, 20.0),
        ]
        .into_iter()
        .flatten(),
    )
}

fn main() {
    snapshot::run(&[
        ("marks", |app| app.stage((760.0, 600.0), marks)),
        ("dray-set", |app| app.stage((760.0, 600.0), dray_set)),
        ("library", |app| app.stage((760.0, 600.0), library)),
        ("prs", |app| app.stage((760.0, 600.0), prs)),
        ("file-icons", |app| app.stage((760.0, 600.0), file_icons)),
    ]);
}
