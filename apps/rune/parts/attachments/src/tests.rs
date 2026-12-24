use rune::Tx;
use ui_base::{App, Page, View, fixture};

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
