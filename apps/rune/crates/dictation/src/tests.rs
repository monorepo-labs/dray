//! `useTranscription.ts` has no tests of its own, so these hold the rules its
//! comments give: what each outcome says and keeps, and that presses never race.

use std::cell::RefCell;

use ui_base::landing::landing;
use ui_base::rune::Tx;
use ui_base::{json, Action, App, Page, Part, Reply, Sound, Start, Value};

use crate::recorder::{self, Phase, Recorder, NO_AUDIO};

/// The desktop's files bring tests that save recordings and sweep old ones, so
/// no test here ever sees this machine's own `~/.dray`. Set before `main`,
/// while nothing else runs that could read it.
#[ctor::ctor(unsafe)]
fn a_home_of_their_own() {
    std::env::set_var("DRAY_HOME", std::env::temp_dir().join("dray-dictation-tests"));
}

#[tokio::test]
async fn recordings_are_saved_in_the_tests_own_home() {
    let dir = dray_core::store::app_subdir("recordings").await.unwrap();
    assert!(dir.starts_with(std::env::temp_dir()), "{}", dir.display());
}

type Land = Box<dyn FnOnce(&mut App, Reply, &mut Tx) + Send>;

thread_local! {
    /// The calls that are out, each waiting for the test to answer it.
    static OUT: RefCell<Vec<(&'static str, Value, Land)>> = const { RefCell::new(Vec::new()) };
}

/// Takes a call instead of the engine.
pub(crate) fn hold(_: &mut App, cmd: &'static str, args: &Value, land: Land) -> Option<Land> {
    OUT.with_borrow_mut(|out| out.push((cmd, args.clone(), land)));
    None
}

/// Which calls are out.
fn out() -> Vec<&'static str> {
    OUT.with_borrow(|out| out.iter().map(|(cmd, ..)| *cmd).collect())
}

/// Answers the oldest call, which must be `cmd`, and gives back what it asked with.
fn answer(app: &mut App, cmd: &str, reply: Result<Value, &str>) -> Value {
    let (sent, args, land) = OUT.with_borrow_mut(|out| out.remove(0));
    assert_eq!(sent, cmd);
    land(app, reply.map_err(|e| json!(e)), &mut Tx::default());
    args
}

/// Stands in for the composer: holds what is asked of it.
struct Composer;

#[derive(Default)]
struct Asked(Vec<Action>);

impl Part for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Asked>().0.push(action.clone());
        true
    }
}

fn app(session: Option<&str>) -> App {
    let mut app = App::with_parts(&[&Composer]);
    if let Some(session) = session {
        app.nav.page = Page::Task;
        app.nav.session = Some(session.into());
    }
    app
}

/// What was asked of the composer since the last look, bar errors being cleared
/// and the tones.
fn asked(app: &mut App) -> Vec<Action> {
    let mut asked = std::mem::take(&mut app.part_mut::<Asked>().0);
    asked.retain(|a| !matches!(a, Action::ComposerError(None) | Action::Play(_)));
    asked
}

fn said(text: &str) -> Vec<Action> {
    vec![Action::ComposerError(Some(text.into()))]
}

fn append(composer: Option<&str>, text: &str) -> Action {
    Action::AppendDraft {
        composer: composer.map(str::to_string),
        text: text.into(),
    }
}

fn phase(app: &App) -> Phase {
    app.part::<Recorder>().map_or(Phase::Idle, |r| r.phase)
}

fn saved(app: &App) -> Option<&str> {
    app.part::<Recorder>()?.saved_audio.as_deref()
}

fn can_again(app: &App, target: Option<&str>) -> bool {
    app.part::<Recorder>()
        .is_some_and(|r| r.can_again(&target.map(str::to_string)))
}

/// Presses the shortcut and lets the microphone open.
fn record(app: &mut App) {
    recorder::toggle(app, &mut Tx::default());
    answer(app, "start_transcription", Ok(Value::Null));
    assert_eq!(phase(app), Phase::Recording);
}

/// Records and stops with this outcome.
fn dictate(app: &mut App, outcome: Value) {
    record(app);
    recorder::toggle(app, &mut Tx::default());
    assert_eq!(phase(app), Phase::Transcribing);
    answer(app, "stop_transcription", Ok(outcome));
    assert_eq!(phase(app), Phase::Idle);
}

fn kept(text: &str, path: &str) -> Value {
    json!({ "kind": "textKept", "value": { "text": text, "audioPath": path } })
}

fn failed(message: &str, path: Option<&str>) -> Value {
    json!({ "kind": "failed", "value": { "message": message, "audioPath": path } })
}

#[test]
fn words_land_in_the_draft_and_take_the_caret_back() {
    let mut app = app(Some("a"));
    dictate(&mut app, json!({ "kind": "text", "value": "open the panel" }));
    assert_eq!(
        asked(&mut app),
        [append(Some("a"), "open the panel"), Action::FocusComposer]
    );
    assert!(!can_again(&app, Some("a")));
}

#[test]
fn the_draft_is_the_one_spoken_into_not_the_one_on_screen() {
    let mut app = app(Some("a"));
    recorder::toggle(&mut app, &mut Tx::default());
    // Switched while the microphone was still opening.
    app.nav.session = Some("b".into());
    answer(&mut app, "start_transcription", Ok(Value::Null));
    recorder::toggle(&mut app, &mut Tx::default());
    answer(&mut app, "stop_transcription", Ok(kept("about a", "/r/1.wav")));
    // And no focus: the composer on screen holds somebody else's draft.
    assert_eq!(asked(&mut app), [append(Some("a"), "about a")]);
    assert!(can_again(&app, Some("a")) && !can_again(&app, Some("b")));
}

#[test]
fn a_shortcut_over_the_new_task_speaks_into_the_new_task() {
    let mut app = app(Some("a"));
    app.nav.page = Page::NewTask;
    dictate(&mut app, json!({ "kind": "text", "value": "a new idea" }));
    assert_eq!(asked(&mut app)[0], append(None, "a new idea"));
}

#[test]
fn a_shortcut_over_an_open_draft_speaks_into_that_draft() {
    let mut app = app(None);
    app.nav.page = Page::NewTask;
    app.part_mut::<Start>().draft = Some("d".into());
    dictate(&mut app, json!({ "kind": "text", "value": "more" }));
    let asked = asked(&mut app);
    assert_eq!(asked[0], append(Some("draft:d"), "more"));
    assert!(matches!(asked[1], Action::FocusComposer));
}

#[test]
fn a_tone_marks_the_microphone_open_and_another_the_words() {
    let mut app = app(None);
    let tones = |app: &mut App| {
        let asked = std::mem::take(&mut app.part_mut::<Asked>().0);
        let tone = |a| if let Action::Play(sound) = a { Some(sound) } else { None };
        asked.into_iter().filter_map(tone).collect::<Vec<_>>()
    };
    recorder::start(&mut app, None, &mut Tx::default());
    assert!(tones(&mut app).is_empty());
    answer(&mut app, "start_transcription", Ok(Value::Null));
    assert_eq!(tones(&mut app), [Sound::DictationStart]);
    recorder::stop(&mut app);
    answer(
        &mut app,
        "stop_transcription",
        Ok(json!({ "kind": "text", "value": "hi" })),
    );
    assert_eq!(tones(&mut app), [Sound::DictationStop]);
}

#[test]
fn a_second_press_while_the_microphone_opens_does_nothing() {
    let mut app = app(None);
    let tx = &mut Tx::default();
    recorder::toggle(&mut app, tx);
    recorder::toggle(&mut app, tx);
    recorder::start(&mut app, Some("b".into()), tx);
    assert_eq!(out(), ["start_transcription"]);
    answer(&mut app, "start_transcription", Ok(Value::Null));
    recorder::toggle(&mut app, tx);
    recorder::toggle(&mut app, tx);
    recorder::cancel(&mut app, tx);
    assert_eq!(out(), ["stop_transcription"]);
    answer(&mut app, "stop_transcription", Ok(json!({ "kind": "empty" })));
}

#[test]
fn a_recording_goes_on_in_an_app_that_started_over() {
    let tx = &mut Tx::default();
    let mut before = app(Some("a"));
    recorder::toggle(&mut before, tx);
    // The microphone was still opening.
    let mut open = app(None);
    recorder::carry(&mut before, &mut open);
    answer(&mut open, "start_transcription", Ok(Value::Null));
    assert_eq!(phase(&open), Phase::Recording);
    assert!(recorder::escape(&mut open, tx));

    let mut again = app(None);
    recorder::carry(&mut open, &mut again);
    assert!(!again.part::<Recorder>().unwrap().discard_armed);
    recorder::toggle(&mut again, tx);
    answer(
        &mut again,
        "stop_transcription",
        Ok(json!({ "kind": "text", "value": "hi" })),
    );
    assert_eq!(asked(&mut again), [append(Some("a"), "hi")]);
}

#[test]
fn a_start_waits_for_the_cancel_before_it() {
    let mut app = app(None);
    let tx = &mut Tx::default();
    record(&mut app);
    recorder::cancel(&mut app, tx);
    assert_eq!(phase(&app), Phase::Idle);
    recorder::toggle(&mut app, tx);
    assert_eq!(out(), ["cancel_transcription"]);
    answer(&mut app, "cancel_transcription", Ok(Value::Null));
    record(&mut app);
}

#[test]
fn refusals_say_where_to_go_and_leave_the_last_recording_on_offer() {
    let mut app = app(None);
    dictate(&mut app, failed("no", Some("/r/1.wav")));
    asked(&mut app);
    let tx = &mut Tx::default();

    recorder::toggle(&mut app, tx);
    answer(&mut app, "start_transcription", Ok(json!({ "kind": "needsModel" })));
    assert_eq!(asked(&mut app), [Action::OpenSettings("transcription")]);

    recorder::toggle(&mut app, tx);
    answer(
        &mut app,
        "start_transcription",
        Ok(json!({ "kind": "needsPermission" })),
    );
    let settings = "Dray needs microphone access. Turn it on in System Settings › Privacy & Security › Microphone.";
    assert_eq!(asked(&mut app), said(settings));

    recorder::toggle(&mut app, tx);
    answer(&mut app, "start_transcription", Err("could not open the microphone"));
    assert_eq!(asked(&mut app), said("could not open the microphone"));

    assert_eq!((phase(&app), saved(&app)), (Phase::Idle, Some("/r/1.wav")));
    record(&mut app);
    assert_eq!(saved(&app), None);
}

#[test]
fn every_outcome_without_words_says_so() {
    let mut app = app(None);
    let mut case = |outcome: Value, line: &str, audio: Option<&str>| {
        dictate(&mut app, outcome);
        assert_eq!(asked(&mut app), said(line));
        assert_eq!(saved(&app), audio);
    };
    case(json!({ "kind": "noAudio" }), NO_AUDIO, None);
    case(json!({ "kind": "empty" }), "Nothing was said.", None);
    case(
        failed("it broke", Some("/r/1.wav")),
        "Transcription failed: it broke",
        Some("/r/1.wav"),
    );
    case(
        failed("it broke", None),
        "Transcription failed, and the recording could not be saved: it broke",
        None,
    );

    dictate(
        &mut app,
        json!({ "kind": "needsModel", "value": { "audioPath": "/r/2.wav" } }),
    );
    assert_eq!(asked(&mut app), [Action::OpenSettings("transcription")]);
    assert_eq!(saved(&app), Some("/r/2.wav"));
}

#[test]
fn a_stop_that_errors_says_it_and_frees_the_recorder() {
    let mut app = app(None);
    record(&mut app);
    recorder::stop(&mut app);
    answer(&mut app, "stop_transcription", Err("resample failed"));
    assert_eq!(asked(&mut app), said("resample failed"));
    record(&mut app);
}

#[test]
fn retry_reads_the_saved_audio_and_retires_on_words() {
    let mut app = app(Some("a"));
    dictate(&mut app, failed("no", Some("/r/1.wav")));
    asked(&mut app);
    recorder::retry(&mut app, &mut Tx::default());
    assert_eq!(phase(&app), Phase::Transcribing);
    let args = answer(&mut app, "retry_transcription", Ok(kept("at last", "/r/1.wav")));
    assert_eq!(args, json!({ "path": "/r/1.wav" }));
    assert_eq!(asked(&mut app), [append(Some("a"), "at last"), Action::FocusComposer]);
    assert_eq!(saved(&app), None);
    assert!(can_again(&app, Some("a")));
}

#[test]
fn a_retry_whose_file_is_gone_stops_offering_it() {
    let mut app = app(None);
    dictate(&mut app, failed("no", Some("/r/1.wav")));
    asked(&mut app);
    recorder::retry(&mut app, &mut Tx::default());
    answer(&mut app, "retry_transcription", Err("/r/1.wav is not there any more"));
    assert_eq!(asked(&mut app), said("/r/1.wav is not there any more"));
    assert_eq!(saved(&app), None);
    recorder::retry(&mut app, &mut Tx::default());
    assert!(out().is_empty());
}

#[test]
fn transcribe_again_puts_the_new_words_in_the_old_ones_place() {
    let mut app = app(Some("a"));
    dictate(&mut app, kept(" the parser ", "/r/1.wav"));
    asked(&mut app);
    recorder::again(&mut app, Some("a".into()), &mut Tx::default());
    let args = answer(&mut app, "retry_transcription", Ok(kept(" the purser ", "/r/1.wav")));
    assert_eq!(args, json!({ "path": "/r/1.wav" }));
    let swap = |old: &str, new: &str| Action::ReplaceInDraft {
        composer: Some("a".into()),
        old: old.into(),
        new: new.into(),
    };
    assert_eq!(asked(&mut app), [swap("the parser", "the purser")]);
    // The same file, so nothing is thrown away.
    assert!(out().is_empty() && can_again(&app, Some("a")));

    recorder::again(&mut app, Some("a".into()), &mut Tx::default());
    answer(
        &mut app,
        "retry_transcription",
        Ok(json!({ "kind": "text", "value": "the parser" })),
    );
    assert_eq!(asked(&mut app), [swap("the purser", "the parser")]);
    assert!(!can_again(&app, Some("a")));
}

#[test]
fn transcribe_again_without_an_answer_leaves_the_words() {
    let mut app = app(None);
    let mut case = |reply: Result<Value, &str>, expected: Vec<Action>, still: bool| {
        dictate(&mut app, kept("words", "/r/1.wav"));
        asked(&mut app);
        recorder::again(&mut app, None, &mut Tx::default());
        answer(&mut app, "retry_transcription", reply);
        assert_eq!(asked(&mut app), expected);
        assert_eq!(can_again(&app, None), still);
        assert_eq!((phase(&app), saved(&app)), (Phase::Idle, None));
    };
    let stay = "No words heard this time. The words from before stay.";
    case(Ok(json!({ "kind": "empty" })), said(stay), false);
    case(
        Ok(failed("it broke", Some("/r/1.wav"))),
        said("Transcription failed: it broke"),
        true,
    );
    case(Ok(json!({ "kind": "noAudio" })), vec![], true);
    let needs = json!({ "kind": "needsModel", "value": { "audioPath": "/r/1.wav" } });
    case(Ok(needs), vec![Action::OpenSettings("transcription")], true);
    case(Err("gone"), said("gone"), false);
}

#[test]
fn a_kept_recording_goes_with_its_draft_or_with_a_newer_one() {
    let mut app = app(Some("a"));
    dictate(&mut app, kept("one", "/r/1.wav"));
    dictate(&mut app, kept("two", "/r/2.wav"));
    let gone = answer(&mut app, "discard_recording", Ok(Value::Null));
    assert_eq!(gone, json!({ "path": "/r/1.wav" }));

    let a = Some("a".to_string());
    recorder::draft_written(&mut app, &a, "one two and more");
    recorder::draft_written(&mut app, &None, "");
    assert!(out().is_empty() && can_again(&app, Some("a")));
    recorder::draft_written(&mut app, &a, "  \n");
    let gone = answer(&mut app, "discard_recording", Ok(Value::Null));
    assert_eq!(gone, json!({ "path": "/r/2.wav" }));
    assert!(!can_again(&app, Some("a")));
}

#[test]
fn esc_arms_the_discard_and_a_second_throws_it_away() {
    let mut app = app(None);
    let tx = &mut Tx::default();
    let armed = |app: &App| app.part::<Recorder>().is_some_and(|r| r.discard_armed);
    assert!(!recorder::escape(&mut app, tx));

    record(&mut app);
    assert!(recorder::escape(&mut app, tx));
    assert!(armed(&app) && phase(&app) == Phase::Recording && out().is_empty());
    // Three seconds pass.
    recorder::settle(&mut app, 1);
    assert!(!armed(&app));
    // An older arming's timer leaves a newer one alone.
    recorder::escape(&mut app, tx);
    recorder::settle(&mut app, 1);
    assert!(armed(&app));

    assert!(recorder::escape(&mut app, tx));
    assert!(!armed(&app) && phase(&app) == Phase::Idle);
    answer(&mut app, "cancel_transcription", Ok(Value::Null));
    assert!(asked(&mut app).is_empty());
}

#[test]
fn stopping_disarms_the_discard() {
    let mut app = app(None);
    record(&mut app);
    recorder::escape(&mut app, &mut Tx::default());
    recorder::stop(&mut app);
    assert!(!recorder::escape(&mut app, &mut Tx::default()));
    answer(&mut app, "stop_transcription", Ok(json!({ "kind": "empty" })));
    record(&mut app);
    assert!(!app.part::<Recorder>().unwrap().discard_armed);
}

#[test]
fn a_sleep_stops_a_recording_and_nothing_else() {
    let mut app = app(None);
    let tx = &mut Tx::default();
    recorder::interrupted(&mut app, tx);
    assert!(out().is_empty());
    record(&mut app);
    recorder::interrupted(&mut app, tx);
    // A stop already under way gets the parked audio anyway.
    recorder::interrupted(&mut app, tx);
    assert_eq!(out(), ["stop_transcription"]);
    answer(
        &mut app,
        "stop_transcription",
        Ok(failed("the Mac went to sleep", Some("/r/1.wav"))),
    );
    assert_eq!(asked(&mut app), said("Transcription failed: the Mac went to sleep"));
}

#[tokio::test]
async fn the_island_is_answered_for_dictation_and_for_its_own_recording_alone() {
    let ask = async |cmd: &str| crate::engine::answer_host(cmd, &json!({ "via": "island" })).await;
    assert_eq!(ask("list_projects").await, None);
    assert_eq!(
        ask("select_transcription_model").await,
        None,
        "a setting is the window's"
    );
    // It holds none, as when the window has started since.
    let moved = Some(Err(json!("Dictation moved to Dray's window.")));
    assert_eq!(ask("stop_transcription").await, moved);
    assert_eq!(ask("cut_transcription").await, moved);
    assert_eq!(ask("transcription_level").await, Some(Ok(json!(0.0))));
    assert_eq!(ask("cancel_transcription").await, Some(Ok(Value::Null)));
    let pathless = Some(Err(json!("retry_transcription wants a path")));
    assert_eq!(ask("retry_transcription").await, pathless);
    for cmd in crate::engine::HOSTED {
        let other = crate::engine::answer_host(cmd, &json!({})).await;
        assert_eq!(other, Some(Err(json!(format!("unknown command {cmd}")))));
    }
}

#[tokio::test]
async fn the_islands_words_let_their_recording_go() {
    use dray_core::transcription::TranscribeOutcome::{Failed, Text, TextKept};
    let parked = || async { crate::engine::recordings::save(&[0.1; 1_600]).await.unwrap() };
    let path = parked().await;
    let audio_path = path.to_string_lossy().into_owned();
    let text = "hello".to_string();
    let words = crate::engine::handed_over(TextKept { text, audio_path }).await;
    assert_eq!((words, path.exists()), (Text("hello".into()), false));

    let path = parked().await;
    let audio_path = Some(path.to_string_lossy().into_owned());
    let message = "no memory".to_string();
    let failed = Failed { message, audio_path };
    assert_eq!(crate::engine::handed_over(failed.clone()).await, failed);
    assert!(path.exists(), "Retry reads it again");
    crate::engine::recordings::discard(&path).await;
}

/// Any of these left to the wire would reach a server, which knows none of the
/// writes and would answer the rest for itself.
#[test]
fn the_app_answers_every_dictation_command() {
    let dictation = |cmd: &&&str| cmd.contains("transcri") && !cmd.contains("cloud") || **cmd == "discard_recording";
    for cmd in ui_wire::APP_COMMANDS.iter().filter(dictation) {
        let answered = crate::engine::work(cmd, &json!({})).is_some();
        // The level is `engine::peak`, read with no call at all.
        assert!(answered || *cmd == "transcription_level", "{cmd}");
    }
    assert!(crate::engine::work("list_projects", &json!({})).is_none());
}

#[test]
fn a_wave_greets_words_on_the_new_task_page_and_nothing_else() {
    let words = || json!({ "kind": "text", "value": "a new idea" });
    let greeted = |app: &App| landing(app).map(|l| l.words.clone());
    let new_task = || {
        let mut app = app(None);
        app.nav.page = Page::NewTask;
        app
    };

    // Nothing while they are being written, however long that takes.
    let mut heard = new_task();
    record(&mut heard);
    recorder::toggle(&mut heard, &mut Tx::default());
    assert!(phase(&heard) == Phase::Transcribing && landing(&heard).is_none());
    answer(&mut heard, "stop_transcription", Ok(words()));
    assert_eq!(greeted(&heard).as_deref(), Some("a new idea"));

    let mut chat = app(Some("a"));
    dictate(&mut chat, words());
    let mut silent = new_task();
    dictate(&mut silent, json!({ "kind": "empty" }));
    let mut lost = new_task();
    dictate(&mut lost, failed("no", None));
    let mut cancelled = new_task();
    record(&mut cancelled);
    recorder::cancel(&mut cancelled, &mut Tx::default());
    answer(&mut cancelled, "cancel_transcription", Ok(Value::Null));
    let mut still = new_task();
    let mut facts = still.window.get();
    facts.reduced_motion = true;
    still.window.set(facts);
    dictate(&mut still, words());
    for app in [chat, silent, lost, cancelled, still] {
        assert_eq!(greeted(&app), None);
    }
}

#[test]
fn the_light_waits_for_words_only_on_the_new_task_page() {
    let mut app = app(None);
    app.nav.page = Page::NewTask;
    record(&mut app);
    recorder::toggle(&mut app, &mut Tx::default());
    let waits = |app: &mut App| {
        recorder::follow(app);
        app.part_mut::<Recorder>().waits()
    };
    assert!(waits(&mut app));
    app.nav.page = Page::Task;
    app.nav.session = Some("a".into());
    assert!(!waits(&mut app));
    answer(&mut app, "stop_transcription", Ok(json!({ "kind": "empty" })));
}
