//! What lies behind the new task page: the voice's glow, under the holiday scene.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use rune::{El, Key, KeyEvent, Mods, Runtime, Tx, el};
use ui_base::landing::{land, landing};
use ui_base::{Action, App, Page, Part, Place, Value, snapshot};
use ui_dictation::recorder::{self, Recorder};

use crate::world;

static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// Stands in for the scene, and counts each time it comes or goes.
struct Scene;

impl Part for Scene {
    fn id(&self) -> &'static str {
        "scene"
    }

    fn draw(&self, place: Place, _: &App) -> Option<El> {
        let count = |_: &mut App, _: &mut Tx| {
            CHANGES.fetch_add(1, Relaxed);
        };
        matches!(place, Place::Backdrop(Page::NewTask))
            .then(|| el().key("scene").w_full().h_full().on_mount(count).on_unmount(count))
    }
}

fn layers(rt: &mut Runtime<App>) -> Vec<String> {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let all = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key);
    all.filter(|k| ["scene", "dictation/page-beam"].contains(&k.as_str()))
        .collect()
}

#[test]
fn dictating_lights_a_glow_under_the_scene_and_never_restarts_it() {
    let mut app = App::bare();
    world::fill(&mut app);
    app.use_parts(&[&part_dictation::Dictation, &part_shell::Shell, &Scene]);
    app.answers(&[("start_transcription", Value::Null)]);
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    let mut rt = snapshot::headless(app);
    assert_eq!(layers(&mut rt), ["scene"]);
    for _ in 0..2 {
        rt.update(|app: &mut App, tx| {
            recorder::start(app, None, tx);
            app.part_mut::<Recorder>().hold_beam(1.0);
        });
        assert_eq!(layers(&mut rt), ["dictation/page-beam", "scene"]);
        rt.update(|app: &mut App, _| app.part_mut::<Recorder>().beam_out());
        assert_eq!(layers(&mut rt), ["scene"]);
    }
    assert_eq!(CHANGES.load(Relaxed), 1);
}

#[test]
fn the_glow_comes_before_the_scene_among_the_parts() {
    let at = |id| crate::parts::PARTS.iter().position(|p| p.id() == id);
    assert!(at("dictation").is_some() && at("dictation") < at("holiday"));
}

/// The new task's draft holds the words at once, and only they are drawn as landing.
#[test]
fn words_land_after_the_draft() {
    let mut app = App::bare();
    world::fill(&mut app);
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    let mut rt = snapshot::headless(app);
    let append = |rt: &mut Runtime<App>, words: &str| {
        let (composer, text) = (None, words.to_string());
        rt.update(|app: &mut App, tx| app.act(Action::AppendDraft { composer, text }, tx));
    };
    let start = |rt: &Runtime<App>| landing(&rt.state).unwrap().start.get();
    append(&mut rt, "Already here.");
    rt.frame(1.0 / 60.0);
    rt.update(|app: &mut App, _| land(app, None, " and spoken "));
    append(&mut rt, " and spoken ");
    // By the very frame that first draws them.
    rt.frame(1.0 / 60.0);
    let [x, y] = start(&rt);
    assert!((60.0..200.0).contains(&x) && y < 10.0, "{x} {y}");

    // The box is the one the reader was in, and types while they are still coming in.
    let typed = |rt: &Runtime<App>| {
        let field = rt.elements().into_iter().find(|e| e.focused && !e.exiting);
        field.map(|e| (e.key.unwrap_or_default(), e.text.unwrap_or_default()))
    };
    let before = typed(&rt);
    assert!(
        before
            .as_ref()
            .is_some_and(|(_, text)| text == "Already here. and spoken"),
        "{before:?}"
    );
    rt.key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    let after = typed(&rt);
    assert!(
        after
            .as_ref()
            .is_some_and(|(_, text)| text == "Already here. and spokenx"),
        "{after:?}"
    );
}
