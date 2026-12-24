//! `./snap attachments`

use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{El, Tx, col, el, text};
use ui_attachments::{Attachment, halfway, restore, upload};
use ui_base::kit::shadows;
use ui_base::{App, Place, Tray, fixture, json, radius, snapshot, type_};

const VPS: &str = "vps";
const MB: u64 = 1024 * 1024;

fn picture(name: &str, png: &[u8]) -> Attachment {
    let data = STANDARD.encode(png);
    file(name, 40_000, Some(format!("data:image/png;base64,{data}")))
}

fn file(name: &str, size: u64, preview: Option<String>) -> Attachment {
    let mime = preview.is_some().then_some("image/png");
    let file = json!({
        "path": format!("/home/ada/{name}"), "name": name, "mimeType": mime,
        "size": size, "isImage": preview.is_some(), "preview": preview,
    });
    serde_json::from_value(file).expect("an attachment")
}

fn wide() -> Attachment {
    picture("Screenshot 1.png", include_bytes!("../fixtures/wide.png"))
}

fn tall() -> Attachment {
    picture("Phone.png", include_bytes!("../fixtures/tall.png"))
}

fn paper(name: &str) -> Attachment {
    file(name, 12_000, None)
}

/// The composer's card around a tray, with a line where its editor sits.
fn card(app: &App, of: Tray) -> El {
    let look = app.look();
    let c = &look.c;
    let mut card = col().w_full().radius(radius::XXL);
    if !of.new_task {
        card = shadows(card, look.shadow("--shadow-surface"))
            .border(1.0, c.edge_surface)
            .border_layout()
            .fill(c.composer);
    }
    let prompt = text("Follow-up.").font(type_::PROMPT).color(c.muted_foreground);
    let editor = col().py(16.0).px(if of.new_task { 4.0 } else { 16.0 }).child(prompt);
    let card = card
        .children(app.draw(Place::Attachments(of)))
        .child(editor)
        .children(app.draw(Place::DropToAttach));
    el().w_full().padding(16.0).child(card)
}

fn here(app: &App) -> El {
    card(app, tray("local"))
}

fn there(app: &App) -> El {
    card(app, tray(VPS))
}

fn tray(server: &str) -> Tray<'_> {
    Tray {
        key: Some("idle"),
        new_task: false,
        server,
        takes_images: true,
    }
}

fn holding(app: &mut App, files: Vec<Attachment>) {
    app.use_parts(&[&part_attachments::Attachments]);
    fixture::world(app);
    app.open("idle");
    restore(app, Some("idle"), files, &mut Tx::default());
}

fn main() {
    snapshot::run(&[
        ("tray", |app| {
            let long = "Quarterly revenue by region and product line, final v3 (reviewed).csv";
            holding(app, vec![wide(), tall(), paper("notes.md"), paper(long)]);
            app.stage((800.0, 160.0), here);
        }),
        ("one", |app| {
            holding(app, vec![paper("a.ts")]);
            app.stage((800.0, 160.0), here);
        }),
        ("empty", |app| {
            holding(app, Vec::new());
            app.stage((800.0, 90.0), here);
        }),
        ("many", |app| {
            let mut files = vec![wide(), tall()];
            files.extend((1..=30).map(|n| paper(&format!("report-{n}.pdf"))));
            holding(app, files);
            app.stage((800.0, 560.0), here);
        }),
        ("new-task", |app| {
            holding(app, Vec::new());
            app.nav.page = ui_base::Page::NewTask;
            restore(app, None, vec![wide(), paper("notes.md")], &mut Tx::default());
            app.stage((800.0, 160.0), |app| {
                let of = Tray {
                    key: None,
                    new_task: true,
                    ..tray("local")
                };
                card(app, of)
            });
        }),
        ("text-only", |app| {
            holding(app, vec![wide(), paper("notes.md")]);
            app.stage((800.0, 190.0), |app| {
                let of = Tray {
                    takes_images: false,
                    ..tray("local")
                };
                card(app, of)
            });
        }),
        ("uploading", |app| {
            let films = [file("demo.mov", 180 * MB, None), file("log.txt", 20 * MB, None)];
            let mut files = vec![wide(), tall(), paper("notes.md")];
            files.extend(films);
            holding(app, files);
            app.answers_with(vec![("upload_attachment", Arc::new(|_| Ok(json!("/srv/copy"))))]);
            halfway(app, VPS, "/home/ada/Phone.png", 18_300, 40_000);
            halfway(app, VPS, "/home/ada/log.txt", 0, 20 * MB);
            app.stage((800.0, 200.0), there);
        }),
        ("failed", |app| {
            holding(app, vec![wide(), paper("notes.md")]);
            let refused = "Could not upload Screenshot 1.png: connection reset by peer";
            app.answers_with(vec![("upload_attachment", Arc::new(move |_| Err(refused.into())))]);
            let path = "/home/ada/Screenshot 1.png";
            upload(app, VPS, path, 1, &mut Tx::default(), |_, _, _| {});
            app.answers_with(vec![("upload_attachment", Arc::new(|_| Ok(json!("/srv/copy"))))]);
            app.stage((800.0, 190.0), there);
        }),
        ("drop", |app| {
            holding(app, vec![wide(), paper("notes.md")]);
            app.stage((800.0, 160.0), here);
        }),
    ]);
}
