use serde_json::json;
use ui_base::App;
use ui_base::onboarding::{bot_due, launch, setup_due};

use super::*;
use crate::stores::{NAMED, WINDOWS_ORIGIN, again, by_age, chromium, chromium_stores, newest, webkit, webkit_stores};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
}

/// A folder of the test's own.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("carry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn put(&self, at: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(at);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn store(&self, at: &str) -> PathBuf {
        self.put(at, std::fs::read(fixture("webkit.localstorage")).unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kept(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn onboarded(store: &BTreeMap<String, String>) -> bool {
    store.get("dray.onboarded").is_some_and(|v| v == "1")
}

#[test]
fn webkits_own_store_is_read() {
    let folder = Folder::new("named");
    let store = folder.store(NAMED);
    assert_eq!(webkit_stores(&folder.0, 5), std::slice::from_ref(&store));
    assert!(onboarded(&again(&store, webkit).unwrap().unwrap()));
    let left = std::fs::read_dir(&folder.0).unwrap().count();
    assert_eq!(left, 1, "nothing is written beside that app's own");
    std::fs::write(&store, b"not a store").unwrap();
    assert!(again(&store, webkit).is_err());
}

/// That app is open: its table is behind the log beside it, which it holds.
#[test]
fn a_store_in_use_is_read_with_its_log_and_left_as_it_is() {
    let folder = Folder::new("in-use");
    let store = folder.store(NAMED);
    let app = rusqlite::Connection::open(&store).unwrap();
    app.pragma_update(None, "journal_mode", "wal").unwrap();
    let wide: Vec<u8> = "\"nord\"".encode_utf16().flat_map(u16::to_le_bytes).collect();
    app.execute("INSERT INTO ItemTable VALUES ('ade.codeTheme', ?1)", [wide])
        .unwrap();
    let all = || -> Vec<_> {
        let files = std::fs::read_dir(&folder.0).unwrap().flatten();
        let mut all: Vec<_> = files.map(|f| (f.path(), std::fs::read(f.path()).unwrap())).collect();
        all.sort();
        all
    };
    let before = all();
    let read = again(&store, webkit).unwrap().unwrap();
    assert_eq!(read["ade.codeTheme"], "\"nord\"");
    assert_eq!(all(), before);
}

#[test]
fn a_newer_macs_store_is_told_from_a_dev_builds_by_its_origin() {
    let folder = Folder::new("hashed");
    let ours = folder.store("Default/a1/a1/LocalStorage/localstorage.sqlite3");
    folder.store("Default/b2/b2/LocalStorage/localstorage.sqlite3");
    folder.put("Default/a1/a1/origin", b"\x05\0\0\0\x01tauri\x09\0\0\0\x01localhost\0");
    folder.put("Default/b2/b2/origin", b"\x04\0\0\0\x01http\x09\0\0\0\x01localhost\x01");
    assert_eq!(webkit_stores(&folder.0, 5), [ours]);
}

#[test]
fn chromiums_own_store_is_read_for_its_page_alone() {
    let store = fixture("chromium-leveldb");
    // The port is the capture's: the packaged page has none.
    assert!(onboarded(&chromium(&store, "http://tauri.localhost:8123").unwrap()));
    assert_eq!(chromium(&store, WINDOWS_ORIGIN).unwrap(), BTreeMap::new());
    assert!(chromium(&fixture("nothing-here"), WINDOWS_ORIGIN).is_err());
    assert!(
        again(&fixture("nothing-here"), |s| chromium(s, WINDOWS_ORIGIN))
            .unwrap()
            .is_none()
    );
}

#[test]
fn chromiums_newer_store_is_read_with_what_it_packs() {
    let store = fixture("chromium-sqlite");
    let read = chromium(&store, WINDOWS_ORIGIN).unwrap();
    let projects: Vec<_> = (0..40).map(|i| format!("/a/projects/number-{i}")).collect();
    let all = [
        ("ade.projectOrder", &*json!(projects).to_string()),
        ("ade.space", "\"B\u{fc}ro\""),
        ("ade.spaces", "[\"Home\",\"\u{4ed5}\u{4e8b}\"]"),
        ("ade.updateChannel", "\"beta\""),
        ("ade.zoom", "1.15"),
        ("dray.onboarded", "1"),
    ];
    assert_eq!(read, kept(&all));
    assert_eq!(chromium(&store, "http://localhost").unwrap(), BTreeMap::new());
}

/// That app is open: a change of its is in the log alone.
#[test]
fn chromiums_newer_store_is_read_with_its_log_and_left_as_it_is() {
    let folder = Folder::new("chromium-in-use");
    let store = folder.put("LocalStorage", std::fs::read(fixture("chromium-sqlite")).unwrap());
    let app = rusqlite::Connection::open(&store).unwrap();
    app.pragma_update(None, "journal_mode", "wal").unwrap();
    let zoom = "UPDATE map_entries SET value = x'01312e33' WHERE key = CAST(x'01' || 'ade.zoom' AS BLOB)";
    assert_eq!(app.execute(zoom, []).unwrap(), 1);
    let before = std::fs::read(&store).unwrap();
    assert_eq!(chromium(&store, WINDOWS_ORIGIN).unwrap()["ade.zoom"], "1.3");
    assert_eq!(std::fs::read(&store).unwrap(), before);
}

fn written(file: &Path, day: u64) {
    let at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(day * 86_400);
    let file = File::options().write(true).open(file).unwrap();
    file.set_modified(at).unwrap();
}

#[test]
fn of_chromiums_two_stores_the_one_still_written_is_read() {
    let folder = Folder::new("two-kinds");
    let found = || {
        let mut found = chromium_stores(&folder.0);
        by_age(&mut found);
        found
    };
    assert!(found().is_empty());
    folder.put("Local Storage/leveldb/LOCK", "");
    assert!(found().is_empty(), "what is left of a store is none");

    let old = folder.0.join("Local Storage/leveldb");
    for file in std::fs::read_dir(fixture("chromium-leveldb")).unwrap().flatten() {
        std::fs::copy(file.path(), old.join(file.file_name())).unwrap();
    }
    assert_eq!(found(), std::slice::from_ref(&old));
    let new = folder.put("LocalStorage", std::fs::read(fixture("chromium-sqlite")).unwrap());
    for file in std::fs::read_dir(&old).unwrap().flatten() {
        written(&file.path(), 3);
    }
    written(&new, 2);
    assert_eq!(found(), [new.clone(), old.clone()]);
    // Its log counts.
    written(&folder.put("LocalStorage-wal", ""), 4);
    assert_eq!(found(), [old.clone(), new.clone()]);

    let which = |stores: &[PathBuf]| {
        let read = |store: &Path| Ok(kept(&[("read", store.to_str().unwrap())]));
        newest(stores, read).unwrap().unwrap()["read"].clone()
    };
    assert_eq!(which(&found()), new.to_str().unwrap());
    // The LevelDB holds nothing for this page.
    let read = |store: &Path| chromium(store, WINDOWS_ORIGIN);
    assert!(onboarded(&newest(&[new, old.clone()], read).unwrap().unwrap()));
    assert_eq!(newest(&[old], read).unwrap(), Some(BTreeMap::new()));
    assert_eq!(newest(&[], read).unwrap(), None);
}

#[test]
fn a_value_that_will_not_unpack_is_left_out_alone() {
    let folder = Folder::new("packed");
    let store = folder.put("LocalStorage", std::fs::read(fixture("chromium-sqlite")).unwrap());
    let mut whole = chromium(&store, WINDOWS_ORIGIN).unwrap();
    whole.remove("ade.projectOrder").unwrap();
    for change in ["value = x'00'", "value_compression_type = 9"] {
        let app = rusqlite::Connection::open(&store).unwrap();
        let change = format!("UPDATE map_entries SET {change} WHERE value_compression_type > 0");
        assert_eq!(app.execute(&change, []).unwrap(), 1);
        drop(app);
        assert_eq!(chromium(&store, WINDOWS_ORIGIN).unwrap(), whole);
    }
}

/// One of each, as that app writes it, and what this one is to hold.
#[test]
fn each_setting_comes_over_in_this_apps_form() {
    let same = [
        ("ade.sidebarCollapsed", "true"),
        ("ade.zoom", "1.15"),
        ("ade.sidebarWidth", "287.5"),
        ("ade.rightPanelWidth.5eed0001", "640"),
        ("ade.diffStyle", r#""unified""#),
        ("ade.space", r#""Work""#),
        ("ade.spaces", r#"["Home","Work"]"#),
        ("ade.projectOrder", r#"["/a/notes","dray://srv1/b"]"#),
        ("ade.disabledAgents", r#"["fx","acp:goose"]"#),
        (
            "ade.shortcuts",
            r#"{"search":{"key":"l","meta":true,"shift":false,"alt":true},"mode.toggle":null}"#,
        ),
        (
            "ade.digitChords",
            r#"{"session.jump":{"meta":false,"ctrl":true,"alt":false,"shift":false}}"#,
        ),
        (
            "ade.composerPrefs",
            r#"{"harness":"codex","modelByHarness":{"codex":"gpt-6-sol"},"effortByModel":{"gpt-6-sol":"xhigh"},"permissionMode":"auto","useWorktree":true,"fast":false}"#,
        ),
        (
            "ade.splitGroups",
            r#"[{"id":1,"columns":[["a"],["b","c"]],"space":null}]"#,
        ),
        ("ade.openFiles", r#"{"a":{"paths":["/a/b.ts"],"active":"/a/b.ts"}}"#),
        ("ade.breakReminder", r#"{"on":true,"minutes":45,"off":["Push-ups"]}"#),
        (
            "ade.handoff",
            r#"[{"kind":"builtin","id":"commit","on":true},{"kind":"custom","id":"x1","label":"","prompt":"run the tests"}]"#,
        ),
        (
            "ade.browserDevices",
            r#"[{"id":"custom-1","label":"Mine","width":390,"height":844}]"#,
        ),
        ("dray.sandboxServer.e2b", r#""srv1""#),
        ("dray.sandboxPicks", r#"{"github.com/acme/app":"e2b"}"#),
        (
            "dray.serverOrgs",
            r#"{"srv1":{"id":"o1","name":"Acme","slug":"acme"},"srv2":null}"#,
        ),
        ("dray.holidayMode", "false"),
    ];
    for (key, text) in same {
        assert_eq!(
            forms::read(key, text),
            Some(serde_json::from_str(text).unwrap()),
            "{key}"
        );
    }
    let words = [
        ("ade.theme", "gruvbox"),
        ("ade.mode", "light"),
        ("dray.signInSkipped", "1"),
        ("dray.useDays", r#"{"n":3,"last":"2026-12-24"}"#),
        ("dray.lastSignInMethod", "github"),
        ("dray.addServerOrg", "4021"),
        ("dray.cloudOrg.acme/app", "o1"),
    ];
    for (key, text) in words {
        assert_eq!(forms::read(key, text), Some(json!(text)), "{key}");
    }
}

#[test]
fn what_says_nothing_here_is_left_behind() {
    let left = [
        ("ade.theme", "shadcn"),
        ("ade.theme", r#""gruvbox""#),
        ("ade.mode", "sepia"),
        ("dray.onboarded", "0"),
        ("dray.useDays", "3"),
        ("ade.zoom", "9"),
        ("ade.zoom", "nonsense{"),
        ("ade.sidebarWidth", r#""wide""#),
        ("ade.panelSide", r#""top""#),
        ("ade.space", "null"),
        ("ade.spaces", r#"{"a":1}"#),
        ("ade.composerPrefs", "[]"),
        ("dray.serverOrgs", "[]"),
        ("ade.githubRepos", r#"{"local":[]}"#),
        ("ph_phc_posthog", "{}"),
    ];
    for (key, text) in left {
        assert_eq!(forms::read(key, text), None, "{key} {text}");
    }
}

#[test]
fn one_odd_entry_costs_only_itself() {
    let read = |key, text: Value| forms::read(key, &text.to_string()).unwrap();
    assert_eq!(read("ade.spaces", json!(["Work", 3, null])), json!(["Work"]));
    let ours = json!({"id": "custom-1", "label": "Mine", "width": 390, "height": 844});
    let odd = json!({"id": "custom-2", "label": "Odd", "width": 1.5, "height": 844});
    assert_eq!(read("ade.browserDevices", json!([odd, ours])), json!([ours]));
    assert_eq!(
        read(
            "ade.starredModelsByHarness",
            json!({"fx": ["a"], "pi": "b", "codex": []})
        ),
        json!({"fx": ["a"], "codex": []})
    );
    assert_eq!(
        read(
            "ade.composerPrefs",
            json!({"harness": "codex", "effortByModel": {"a": "low", "b": "minimal"}})
        ),
        json!({"harness": "codex", "effortByModel": {"a": "low"}})
    );
}

#[test]
fn what_this_app_already_holds_stands() {
    let mut prefs = Prefs::default();
    prefs.set("ade.theme", "cobalt2");
    prefs.set("ade.starredModelsByHarness", json!({"fx": []}));
    let found = kept(&[
        ("ade.theme", "gruvbox"),
        ("ade.mode", "light"),
        ("ade.fxStarsSeeded", r#"["gateway"]"#),
    ]);
    take(&mut prefs, converted(found));
    assert_eq!(prefs.str("ade.theme"), Some("cobalt2"));
    assert_eq!(prefs.str("ade.mode"), Some("light"));
    assert_eq!(
        prefs.get("ade.fxStarsSeeded"),
        None,
        "stars are one choice between them"
    );
}

/// A home as that app leaves it, on this system.
#[cfg(target_os = "linux")]
mod a_home {
    use super::*;

    const STORE: &str = ".local/share/com.yogesh.dray/localstorage/tauri_localhost_0.localstorage";

    fn run(folder: &Folder, prefs: &mut Prefs) {
        carry(prefs, &stores::Places::under(&folder.0), &[folder.0.join(".dray")]);
    }

    fn write(folder: &Folder, key: &str, text: &str) {
        let store = rusqlite::Connection::open(folder.0.join(STORE)).unwrap();
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let row = rusqlite::params![key, wide];
        store.execute("INSERT INTO ItemTable VALUES (?1, ?2)", row).unwrap();
    }

    #[test]
    fn of_two_both_take_the_word_and_the_one_in_use_stays_so() {
        let folder = Folder::new("two");
        let places = stores::Places::under(&folder.0);
        let (one, two) = (
            folder.store(STORE),
            folder.store(&STORE.replace("tauri", "older/tauri")),
        );
        for (stale, used) in [(&one, &two), (&two, &one)] {
            written(stale, 2);
            written(used, 3);
            back::say(&places, CHANNEL, "\"stable\"").unwrap();
            assert_eq!(stores::stores(&places), [stale.clone(), used.clone()]);
            for store in [stale, used] {
                assert_eq!(webkit(store).unwrap()[CHANNEL], "\"stable\"");
            }
        }
    }

    #[test]
    fn is_carried_over_whole_and_once() {
        let folder = Folder::new("home");
        folder.store(STORE);
        let window = json!({"main": {
            "width": 1100, "height": 740, "x": 0, "y": 0, "prev_x": 40, "prev_y": 60,
            "maximized": true, "visible": true, "decorated": true, "fullscreen": false,
        }});
        folder.put(".config/com.yogesh.dray/.window-state.json", window.to_string());
        let mut prefs = Prefs::load(folder.0.join("rune-ui.json"));
        run(&folder, &mut prefs);
        assert!(!prefs.fresh());
        assert_eq!(prefs.str("dray.onboarded"), Some("1"));
        assert_eq!(
            prefs.get("window").unwrap(),
            &json!({"x": 40, "y": 60, "width": 1100, "height": 740, "maximized": true, "fullscreen": false})
        );
        write(&folder, "ade.zoom", "1.5");
        run(&folder, &mut prefs);
        assert_eq!(prefs.get("ade.zoom"), None, "changed there since");
    }

    /// Dray 0.52.0's own files from Linux, its settings changed by hand and most of
    /// them still in the log. `carried.json` is what they come to.
    #[test]
    fn of_a_real_reader_comes_over_as_it_was_left() {
        let folder = Folder::new("real");
        let real = |name: &str| std::fs::read(fixture("dray-0.52.0").join(name)).unwrap();
        folder.put(STORE, real("tauri_localhost_0.localstorage"));
        folder.put(&format!("{STORE}-wal"), real("tauri_localhost_0.localstorage-wal"));
        folder.put(".config/com.yogesh.dray/.window-state.json", real("window-state.json"));
        let mut prefs = Prefs::default();
        run(&folder, &mut prefs);
        let carried: Map<String, Value> = serde_json::from_slice(&real("carried.json")).unwrap();
        let mut held = prefs.all().clone();
        held.remove(MARK);
        assert_eq!(held, carried);
    }

    #[test]
    fn of_a_reader_new_to_dray_has_nothing_in_it() {
        let folder = Folder::new("new");
        let mut prefs = Prefs::load(folder.0.join("rune-ui.json"));
        run(&folder, &mut prefs);
        assert!(prefs.fresh());
        assert_eq!(prefs.all().len(), 1, "the mark alone");
    }

    #[test]
    fn that_would_not_read_is_tried_once_more() {
        let folder = Folder::new("broken");
        let store = folder.put(STORE, b"not a store");
        let mut prefs = Prefs::load(folder.0.join("rune-ui.json"));
        run(&folder, &mut prefs);
        assert!(!prefs.fresh(), "someone has used Dray here");
        assert!(Got::read(&prefs) == Some(Got::Nothing));
        std::fs::copy(fixture("webkit.localstorage"), &store).unwrap();
        run(&folder, &mut prefs);
        assert_eq!(prefs.str("dray.onboarded"), Some("1"));

        std::fs::write(&store, b"not a store").unwrap();
        let mut prefs = Prefs::default();
        run(&folder, &mut prefs);
        run(&folder, &mut prefs);
        assert!(Got::read(&prefs) == Some(Got::Missed), "and no more than once");
    }

    #[test]
    fn with_no_store_where_it_should_be_is_owed_its_settings() {
        let folder = Folder::new("missed");
        let state = std::fs::read(fixture("dray-0.52.0").join("window-state.json")).unwrap();
        folder.put(".config/com.yogesh.dray/.window-state.json", state);
        let mut prefs = Prefs::default();
        run(&folder, &mut prefs);
        assert!(Got::read(&prefs) == Some(Got::Nothing));
        run(&folder, &mut prefs);
        assert!(Got::read(&prefs) == Some(Got::Missed));
    }

    #[test]
    fn adds_its_work_in_hand_to_what_this_app_has_begun() {
        let held = |id: &str| json!({ "id": id, "key": null, "message": id });
        let mut prefs = Prefs::default();
        prefs.set("ade.boatHeld", json!([held("own"), held("both")]));
        prefs.set("dray.botMoves", json!([]));
        let moved = json!([{ "id": "m", "bot": "b", "from": "local", "to": "srv1" }]);
        let theirs = json!({ "ade.boatHeld": [held("both"), held("theirs")], "dray.botMoves": moved.clone() });
        take(&mut prefs, theirs.as_object().unwrap().clone());
        assert_eq!(
            prefs.get("ade.boatHeld"),
            Some(&json!([held("own"), held("both"), held("theirs")]))
        );
        assert_eq!(
            prefs.get("dray.botMoves"),
            Some(&moved),
            "an empty list is no reason to lose it"
        );
    }

    #[test]
    fn leaves_work_in_hand_to_the_other_app_until_it_is_shut() {
        let folder = Folder::new("in-hand");
        folder.store(STORE);
        write(
            &folder,
            "dray.botMoves",
            r#"[{"id":"m","bot":"b","from":"local","to":"srv1"}]"#,
        );
        write(&folder, "ade.boatHeld", "[]");
        write(&folder, "ade.zoom", "1.5");
        let open = File::create(folder.put(".dray/app.lock", "")).unwrap();
        open.lock().unwrap();
        let mut prefs = Prefs::default();
        run(&folder, &mut prefs);
        run(&folder, &mut prefs);
        assert_eq!((prefs.f32("ade.zoom"), prefs.get("dray.botMoves")), (Some(1.5), None));
        prefs.set("ade.zoom", Value::Null);
        drop(open);
        run(&folder, &mut prefs);
        assert!(prefs.get("dray.botMoves").is_some());
        assert_eq!(prefs.get("ade.zoom"), None, "only what was in hand");
        assert!(Got::read(&prefs) == Some(Got::All));
    }
}

fn launched(pairs: &[(&str, &str)]) -> App {
    let mut app = App::bare();
    take(&mut app.prefs, converted(kept(pairs)));
    launch(&mut app, true);
    app
}

#[test]
fn only_a_reader_that_app_knew_is_spared_the_welcome() {
    assert!(setup_due(&launched(&[])));
    assert!(!setup_due(&launched(&[("dray.onboarded", "1")])));
    assert!(!setup_due(&launched(&[("dray.signedIn", "1")])));
}

#[test]
fn one_who_stopped_at_the_bots_pages_takes_them_up_here() {
    let app = launched(&[("dray.onboarded", "1"), ("dray.onboardingBot", "1")]);
    assert!(!setup_due(&app) && bot_due(&app));
}

/// Kept there and not brought over, each for a reason of its own.
const LEFT: [&str; 7] = [
    // What was last read off a server or a picture. Each is read again.
    "ade.fxModels",
    "ade.githubRepos",
    "dray.pictureRefused",
    "dray.pictureSizes",
    // A developer's own, in a debug build.
    "dray.dev.faceFinish",
    "dray.holidayMoves",
    "dray.pretendHoliday",
];

/// A setting added there wants a line here, or it is lost on the way over.
#[test]
fn every_setting_the_other_app_keeps_is_known_here() {
    fn sources(folder: &Path, all: &mut String) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            if path.is_dir() && name != "demo" {
                sources(&path, all);
            } else if (name.ends_with(".ts") || name.ends_with(".tsx")) && !name.contains(".test.") {
                all.push_str(&std::fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut all = String::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/src"),
        &mut all,
    );
    let named = regex::Regex::new(r#"["'`]((?:ade|dray)\.[A-Za-z][A-Za-z.]*)(["'`]|\$\{)"#).unwrap();
    let samples = [
        "true",
        "1",
        "100",
        "[]",
        "{}",
        "light",
        "gruvbox",
        "github",
        r#"{"n":1,"last":""}"#,
        r#""x""#,
        r#""unified""#,
        r#""left""#,
        r#""control""#,
        r#""prs""#,
        r#""all""#,
        r#""beta""#,
        r#""task""#,
        r#"[{"id":"x","message":"x","bot":"x","from":"x","to":"x"}]"#,
    ];
    let mut seen = 0;
    for found in named.captures_iter(&all) {
        let key = match &found[1] {
            prefix if prefix.ends_with('.') => format!("{prefix}x"),
            _ if &found[2] == "${" => continue,
            key => key.to_string(),
        };
        let known = samples.iter().any(|text| forms::read(&key, text).is_some());
        assert_ne!(known, LEFT.contains(&key.as_str()), "{key}");
        seen += 1;
    }
    assert!(seen > 70, "{seen} settings found");
}
