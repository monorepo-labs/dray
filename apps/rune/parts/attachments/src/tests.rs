use rune::Tx;
use ui_base::{App, Page, View, fixture, json};

use crate::{Composer, Shown, composer};

fn shown(app: &mut App, key: &str, new_task: bool) {
    app.part_mut::<Composer>().0 = Some(Shown {
        key: Some(key.into()),
        new_task,
    });
}

#[test]
fn files_go_to_the_composer_on_screen_and_nowhere_without_one() {
    let mut app = App::bare();
    fixture::world(&mut app);
    app.nav.page = Page::NewTask;
    assert_eq!(composer(&app), Some(None));
    shown(&mut app, "draft:1", true);
    assert_eq!(composer(&app), Some(Some("draft:1".into())));

    app.open("idle");
    shown(&mut app, "idle", false);
    assert_eq!(composer(&app), Some(Some("idle".into())));
    // Hidden under Settings, not closed.
    app.nav.page = Page::Settings;
    assert_eq!(composer(&app), Some(Some("idle".into())));
    for page in [Page::Issues, Page::Pulls, Page::NewBot] {
        app.nav.page = page;
        assert_eq!(composer(&app), None);
    }
    app.nav.page = Page::Task;
    for view in [View::Browser, View::Changes, View::Files, View::Terminal, View::Run] {
        app.nav.view = view;
        assert_eq!(composer(&app), None);
    }
}

#[test]
fn a_composer_that_leaves_takes_its_tray_with_it_unless_settings_hid_it() {
    let mut app = App::bare();
    shown(&mut app, "draft:1", true);
    app.nav.page = Page::Settings;
    crate::tray::leaves(true)(&mut app, &mut Tx::default());
    assert!(app.part::<Composer>().unwrap().0.is_some());
    app.nav.page = Page::Issues;
    crate::tray::leaves(true)(&mut app, &mut Tx::default());
    assert!(app.part::<Composer>().unwrap().0.is_none());
}

/// As an `<img>` that can't be read has its `alt`.
#[test]
fn a_picture_that_is_none_shows_its_name() {
    let mut app = App::bare();
    fixture::world(&mut app);
    let file = |name: &str, bytes: &str| {
        let preview = format!("data:image/png;base64,{bytes}");
        let file = json!({ "path": name, "name": name, "size": 1, "mimeType": "image/png", "isImage": true, "preview": preview });
        serde_json::from_value(file).expect("an attachment")
    };
    // The second is one white pixel.
    let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4//8/AAX+Av4N70a4AAAAAElFTkSuQmCC";
    ui_attachments::restore(
        &mut app,
        None,
        vec![file("bad.png", "bm9uZQ=="), file("good.png", pixel)],
        &mut Tx::default(),
    );
    app.stage((600.0, 200.0), |app| {
        let tray = ui_base::Tray {
            key: None,
            new_task: true,
            server: ui_base::store::place::LOCAL,
            takes_images: true,
        };
        crate::tray::draw(app, tray)
    });
    let mut rt = ui_base::offscreen(app);
    rt.frame(0.0);
    let said: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert_eq!(said, ["bad.png"]);
}
