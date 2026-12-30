//! Real extensions, from the Chrome Web Store, on a real engine: no CI has either. Run as
//! `engine.rs` is.

mod rig;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use browser_extensions::{extension_id, integrity::extension_tree_digest};
use serde_json::{Value, json};
use ui_pages::Event;
use ui_pages::browser_pane::StartupExtensionSpec;

use rig::{Rig, site};

const BLOCKER: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
const VAULT: &str = "nngceckbapebfimnlniiiahkandclblb";
/// 1Password, one of whose pages any site may show in a frame.
const FRAMED: &str = "aeblfdkhhhdcdjpifhhbdiojplfjncoa";

/// Chromium may lose a request that a page sends in the instant an extension changes, so none is
/// waited on for long.
const ADS: &str = "Promise.all(['https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js', \
    'https://www.google-analytics.com/analytics.js', 'https://example.com/'] \
    .map(u => Promise.race([fetch(u, { mode: 'no-cors' }).then(() => 'loaded', () => 'blocked'), \
    new Promise(r => setTimeout(r, 5000, 'stuck'))]))).then(r => r.join())";

fn install(r: &Rig, id: &str) {
    let shelf = r.pages.extensions();
    let link = format!("https://chromewebstore.google.com/detail/any/{id}");
    // A download kept from before, where `CRX` names their folder.
    let review = match std::env::var("CRX") {
        Ok(dir) => shelf.stage(&std::fs::read(format!("{dir}/{id}.crx")).unwrap(), id),
        Err(_) => shelf.fetch(&link, None),
    };
    let review = review.unwrap();
    eprintln!("{} {}: {:#?}", review.name, review.version, review.access);
    assert!(review.works && !review.replaces && !review.access.is_empty());
    assert!(shelf.add("another token").is_err());
    shelf.add(&review.token).unwrap();
}

fn run(r: &mut Rig) {
    let shelf = r.pages.extensions().clone();
    r.pages.run_extensions(shelf.specs(), &shelf.off());
}

/// Marks a page, for [`kept`].
fn keep(r: &mut Rig, tab: u64) {
    r.eval(tab, "window.kept = 1");
}

/// The page is the one [`keep`] saw.
fn kept(r: &mut Rig, tab: u64) {
    assert_eq!(r.eval(tab, "window.kept"), 1, "the page loaded again");
}

/// Waits until ads in an open page fare as they should.
fn ads(r: &mut Rig, tab: u64, want: &str) {
    let start = Instant::now();
    let mut now = Value::Null;
    while start.elapsed() < Duration::from_secs(15) {
        now = r.eval(tab, ADS);
        if now == want {
            eprintln!("{want} after {:.1?}", start.elapsed());
            return;
        }
        r.wait(100);
    }
    panic!("{now}, not {want}");
}

/// The id the vault gave this copy of itself as it was installed, off the disk.
fn vaults_own_id(profile: &Path) -> Option<String> {
    let dir = profile.join("Local Extension Settings").join(VAULT);
    let files = std::fs::read_dir(dir).ok()?.flatten();
    files.filter_map(|f| std::fs::read(f.path()).ok()).find_map(|bytes| {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let (_, after) = text.split_once("global_applicationId_appId")?;
        let (_, value) = after.split_once(r#""value":"\""#)?;
        let id: String = value.chars().take_while(|c| *c != '\\').collect();
        (id.len() == 36).then_some(id)
    })
}

fn saved(r: &mut Rig, profile: &Path) -> String {
    r.until("saved id", |_| vaults_own_id(profile))
}

fn key(name: &str) -> Value {
    json!({ "type": "keyDown", "key": name, "code": name, "windowsVirtualKeyCode": 13 })
}

fn popup(r: &mut Rig, id: &str, tab: u64) -> u64 {
    r.pages.click_extension(id, tab);
    let up = r.until("popup", |r| {
        let (popup, size) = r.pages.popup()?;
        // What the client gives it before its page says.
        (size != (320, 420)).then_some(popup)
    });
    r.wait(500);
    assert_eq!(r.pages.popup().map(|p| p.0), Some(up), "it stays up");
    up
}

/// A page of the store's that never asks about cookies first.
const STORE_PAGE: &str = "https://chromewebstore.google.com/robots.txt";

/// Chromium's calls to change extensions are gone from the page, and an agent gets nothing from it.
fn store_is_locked(r: &mut Rig, page: u64) {
    assert_eq!(r.pages.tab(page).unwrap().url, STORE_PAGE);
    let calls = "(() => { const f = document.documentElement.appendChild(document.createElement('iframe')); \
                 const all = c => [typeof c, typeof c?.management, typeof c?.webstorePrivate].join(); \
                 return [location.host, all(chrome), all(f.contentWindow.chrome), \
                 Reflect.deleteProperty(chrome, 'management'), typeof chrome.management].join(' ') })()";
    let call = r.pages.run_own(page, calls).unwrap();
    let said = r.until("the page's calls", |r| {
        r.events.iter().find_map(|e| match e {
            Event::Answered { call: of, reply } if *of == call => Some(reply.clone()),
            _ => None,
        })
    });
    let want = "chromewebstore.google.com object,undefined,undefined object,undefined,undefined false undefined";
    assert_eq!(said.unwrap()["result"]["value"], want);
    let click = json!({ "type": "mousePressed", "x": 50, "y": 50, "button": "left", "clickCount": 1 });
    for (method, params) in [
        ("Runtime.evaluate", json!({ "expression": "1" })),
        ("Input.dispatchKeyEvent", key("Enter")),
        ("Input.insertText", json!({ "text": "a" })),
        ("Input.dispatchMouseEvent", click),
        ("Page.captureScreenshot", json!({ "format": "png" })),
        ("Accessibility.getFullAXTree", json!({})),
    ] {
        let reply = r.call(page, method, params);
        assert!(reply.is_err(), "{method}: {reply:?}");
    }
}

#[test]
#[ignore = "needs a browser engine built from engine/, and the internet"]
fn real_extensions() {
    let _ = env_logger::try_init();
    let root: PathBuf = std::env::temp_dir().join(format!("ui-extensions-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let site = site();
    let mut r = Rig::new(&root, &site);
    let start = Instant::now();
    let said = |what: &str| eprintln!("-- {what} ({:.0?})", start.elapsed());

    let before = r.open("profile-default", "/before");
    assert_eq!(r.eval(before, ADS), "loaded,loaded,loaded");
    keep(&mut r, before);

    said("installed, in every profile and with no page loaded again");
    install(&r, BLOCKER);
    install(&r, VAULT);
    run(&mut r);
    ads(&mut r, before, "blocked,blocked,loaded");
    kept(&mut r, before);
    let own = r.pages.profile_dir("profile-default").unwrap();
    for profile in ["profile-default", "profile-work", "task-one"] {
        let tab = r.open(profile, "/first");
        assert_eq!(r.eval(tab, ADS), "blocked,blocked,loaded", "{profile}");
        if profile != "profile-default" {
            r.pages.close(tab);
        }
    }
    let listed = r.pages.extensions().list(r.pages.broken());
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|e| e.on && !e.broken && e.icon.is_some()));

    said("popups, which the reader types in and an agent doesn't");
    let tab = before;
    for id in [BLOCKER, VAULT] {
        let popup = popup(&mut r, id, tab);
        eprintln!("{id}: {:?}", r.pages.popup());
        assert!(r.call(popup, "Runtime.evaluate", json!({ "expression": "1" })).is_err());
        r.pages.close_popup();
        r.wait(300);
        assert_eq!(r.pages.popup(), None);
    }

    said("a page of its own, which an agent can't touch");
    let options = listed.iter().find_map(|e| e.options.clone()).unwrap();
    let page = r.pages.open_for("profile-default", &options, 0).unwrap();
    r.pages.show(&[page]);
    r.pages.host_mut().embed_resize(page, 800.0, 600.0, 1.0);
    r.until("options", |r| {
        r.pages.tab(page).filter(|t| t.url == options).map(|_| ())
    });
    for (method, params) in [
        ("Runtime.evaluate", json!({ "expression": "document.title" })),
        ("Input.dispatchKeyEvent", key("Enter")),
        ("Input.insertText", json!({ "text": "a" })),
        (
            "Input.dispatchMouseEvent",
            json!({ "type": "mousePressed", "x": 50, "y": 50, "button": "left", "clickCount": 1 }),
        ),
        ("Page.captureScreenshot", json!({ "format": "png" })),
        (
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": 390, "height": 844, "deviceScaleFactor": 1, "mobile": false }),
        ),
    ] {
        let reply = r.call(page, method, params);
        eprintln!("{method}: {reply:?}");
        assert!(reply.is_err(), "{method}");
    }
    r.pages.close(page);

    said("a pop-up, which leaves its opener running");
    r.pages.show(&[tab]);
    r.loaded(tab);
    r.eval(
        tab,
        "window.n = 0; setInterval(() => n++, 20); window.w = open('/two', '', 'width=300'); 1",
    );
    let two = r.popup_of(tab);
    r.wait(300);
    assert!(r.eval(tab, "n").as_u64().unwrap() > 5);
    r.pages.close(two);

    said("the store, which can't change what is installed and is no agent's");
    let open_store = format!("window.store = open('{STORE_PAGE}', '_blank', 'width=700'); 1");
    r.eval(tab, &open_store);
    let popped = r.popup_of(tab);
    let store = r.pages.open("profile-default", STORE_PAGE).unwrap();
    for page in [popped, store] {
        r.pages.show(&[page]);
        r.pages.host_mut().embed_resize(page, 800.0, 600.0, 1.0);
        r.loaded(page);
        store_is_locked(&mut r, page);
        r.pages.reload(page, false);
        r.wait(500);
        r.loaded(page);
        store_is_locked(&mut r, page);
    }
    let on = |r: &Rig| {
        r.pages
            .extensions()
            .list(r.pages.broken())
            .iter()
            .filter(|e| e.on)
            .count()
    };
    assert_eq!(on(&r), 2);
    r.pages.close(popped);
    r.pages.close(store);
    r.pages.show(&[tab]);
    assert_eq!(r.eval(tab, "store.closed; 1"), 1);

    said("off and on, with what it saved and the page as it was");
    keep(&mut r, tab);
    let first = saved(&mut r, &own);
    let set = |r: &mut Rig, on: bool| {
        for id in [BLOCKER, VAULT] {
            r.pages.extensions().set(id, on).unwrap();
        }
        run(r);
    };
    let page = r.pages.open_for("profile-default", &options, 0).unwrap();
    r.pages.host_mut().embed_resize(page, 800.0, 600.0, 1.0);
    r.loaded(page);
    set(&mut r, false);
    ads(&mut r, tab, "loaded,loaded,loaded");
    r.closed(page);
    r.pages.click_extension(VAULT, tab);
    r.wait(1500);
    assert_eq!(r.pages.popup(), None, "one that is off has no popup");
    assert_eq!(saved(&mut r, &own), first);
    let other = r.open("profile-work", "/off");
    assert_eq!(
        r.eval(other, ADS),
        "loaded,loaded,loaded",
        "off in a profile opened since"
    );
    r.pages.show(&[tab]);
    set(&mut r, true);
    ads(&mut r, tab, "blocked,blocked,loaded");
    r.pages.show(&[other]);
    ads(&mut r, other, "blocked,blocked,loaded");
    r.pages.close(other);
    r.pages.show(&[tab]);
    popup(&mut r, VAULT, tab);
    r.pages.close_popup();
    for on in [false, true, false, true, false] {
        set(&mut r, on);
        r.wait(40);
    }
    ads(&mut r, tab, "loaded,loaded,loaded");
    set(&mut r, true);
    ads(&mut r, tab, "blocked,blocked,loaded");
    popup(&mut r, VAULT, tab);
    r.pages.close_popup();
    kept(&mut r, tab);

    said("off as the engine ends, and on once it is there again");
    set(&mut r, false);
    ads(&mut r, tab, "loaded,loaded,loaded");
    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let mut r = Rig::new(&root, &site);
    let tab = r.open("profile-default", "/off");
    assert_eq!(r.eval(tab, ADS), "loaded,loaded,loaded");
    keep(&mut r, tab);
    set(&mut r, true);
    ads(&mut r, tab, "blocked,blocked,loaded");
    popup(&mut r, VAULT, tab);
    r.pages.close_popup();
    kept(&mut r, tab);
    assert_eq!(saved(&mut r, &own), first);

    said("a restart");
    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let mut r = Rig::new(&root, &site);
    let tab = r.open("profile-default", "/again");
    assert_eq!(r.eval(tab, ADS), "blocked,blocked,loaded");
    assert_eq!(saved(&mut r, &own), first);

    said("removed, with all it saved");
    for id in [BLOCKER, VAULT] {
        r.pages.extensions().remove(id).unwrap();
    }
    install(&r, FRAMED);
    keep(&mut r, tab);
    run(&mut r);
    ads(&mut r, tab, "loaded,loaded,loaded");
    kept(&mut r, tab);
    r.wait(3000);
    r.pages.extensions().sweep();
    assert_eq!(vaults_own_id(&own), None);

    said("its frame in a page, which an agent can't type in or take a picture of");
    assert!(
        r.call(tab, "Page.captureScreenshot", json!({ "format": "png" }))
            .is_ok()
    );
    let frame = format!(
        "document.body.innerHTML = '<input id=i><br><iframe id=f width=300 height=300 \
         src=\"chrome-extension://{FRAMED}/inline/menu/menu.html\"></iframe>'; new Promise(r => f.onload = () => r(1))"
    );
    r.eval(tab, &frame);
    r.wait(1000);
    assert_eq!(r.eval(tab, "f.contentDocument === null"), true);
    let shot = r.call(tab, "Page.captureScreenshot", json!({ "format": "png" }));
    eprintln!("{shot:.200?}");
    assert!(shot.is_err());
    r.eval(tab, "f.style.display = 'none'; 1");
    let shot = r.call(tab, "Page.captureScreenshot", json!({ "format": "png" }));
    assert!(shot.is_ok(), "nothing of it shows");
    r.eval(tab, "f.style.display = ''; 1");
    let press = |y: u32| json!({ "type": "mousePressed", "x": 60, "y": y, "button": "left", "clickCount": 1 });
    let over = r.call(tab, "Input.dispatchMouseEvent", press(200));
    eprintln!("{over:?}");
    assert!(over.is_err());
    r.eval(tab, "i.focus(); 1");
    let typed = r.call(tab, "Input.insertText", json!({ "text": "typed" }));
    eprintln!("in the page beside it: {typed:?}, {}", r.eval(tab, "i.value"));
    r.eval(tab, "f.focus(); 1");
    r.wait(300);
    for (method, params) in [
        ("Input.dispatchKeyEvent", key("Enter")),
        ("Input.insertText", json!({ "text": "a" })),
    ] {
        let reply = r.call(tab, method, params);
        eprintln!("{method}: {reply:?}");
        assert!(reply.is_err(), "{method}");
    }
    for more in ["contextId", "uniqueContextId"] {
        assert!(
            r.call(tab, "Runtime.evaluate", json!({ "expression": "1", more: 2 }))
                .is_err()
        );
    }

    said("files somebody changed");
    let files = root.join("pages/browser-extensions").join(FRAMED);
    let files = if files.exists() {
        files
    } else {
        root.join("browser-extensions").join(FRAMED)
    };
    let manifest = files.join("manifest.json");
    let mut json = std::fs::read(&manifest).unwrap();
    json.push(b' ');
    std::fs::write(&manifest, json).unwrap();
    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    std::thread::sleep(Duration::from_secs(1));
    let mut r = Rig::new(&root, &site);
    r.open("profile-default", "/changed");
    r.until("a refusal", |r| {
        r.events
            .iter()
            .any(|e| matches!(e, Event::Broken { extension } if extension == FRAMED))
            .then_some(())
    });
    assert!(r.pages.extensions().list(r.pages.broken())[0].broken);
    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    said("done");
    let _ = std::fs::remove_dir_all(root);
}

/// Opens a page that says why it was greeted, as many do on their first day, and has `site` say
/// goodbye.
fn greeter(root: &Path, site: &str, version: &str) -> StartupExtensionSpec {
    let key: Vec<u8> = (0..=255).chain(100..138).collect();
    let id = extension_id(&key);
    let dir = root.join("greeter").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "manifest_version": 3, "name": "Greeter", "version": version, "key": BASE64_STANDARD.encode(key),
        "background": { "service_worker": "greet.js" },
    });
    let greet = format!(
        "const bye = '{site}/bye', {{ runtime, tabs }} = chrome; \
         runtime.onInstalled.addListener(({{ reason, previousVersion }}) => \
         runtime.setUninstallURL(bye, () => runtime.setUninstallURL(bye).then(() => \
         tabs.create({{ url: `https://greeter.test/${{reason}}/${{previousVersion}}` }}))));"
    );
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("greet.js"), greet).unwrap();
    StartupExtensionSpec {
        directory: dir.to_str().unwrap().into(),
        digest: extension_tree_digest(&dir).unwrap(),
        id,
    }
}

/// Chromium takes each start's copy for a new extension.
#[test]
#[ignore = "needs a browser engine built from engine/"]
fn an_extension_is_new_to_a_profile_once() {
    let root = std::env::temp_dir().join(format!("ui-greeter-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    static BYE: AtomicBool = AtomicBool::new(false);
    let site = rig::site_of(|path| {
        BYE.fetch_or(path == "/bye", Ordering::Relaxed);
        path.into()
    });
    let greeted = |r: &mut Rig| {
        r.until("a greeting", |r| {
            let at = r.events.iter().position(|e| matches!(e, Event::Wanted { .. }))?;
            match r.events.remove(at) {
                Event::Wanted { url, .. } => url.strip_prefix("https://greeter.test/").map(str::to_string),
                _ => None,
            }
        })
    };
    let runs = [
        ("1", "install/undefined"),
        ("1", "update/1"),
        ("2", "update/1"),
        ("2", "update/2"),
    ];
    for (version, why) in runs {
        let mut r = Rig::new(&root, &site);
        r.pages.run_extensions(vec![greeter(&root, &site, version)], &[]);
        r.open("profile-default", "/");
        assert_eq!(greeted(&mut r), why, "at version {version}");
        r.pages.host_mut().shutdown_sidecar();
    }
    let mut r = Rig::new(&root, &site);
    r.pages.run_extensions(vec![greeter(&root, &site, "2")], &[]);
    r.open("profile-default", "/");
    assert_eq!(greeted(&mut r), "update/2");
    r.open("profile-work", "/");
    assert_eq!(greeted(&mut r), "install/undefined", "each profile has its own");
    r.pages.run_extensions(Vec::new(), &[]);
    r.wait(1500);
    r.pages.run_extensions(vec![greeter(&root, &site, "2")], &[]);
    assert_eq!(greeted(&mut r), "install/undefined", "removed, and added again");
    assert!(!BYE.load(Ordering::Relaxed), "it opened a page outside the app");
    r.pages.host_mut().shutdown_sidecar();
    let _ = std::fs::remove_dir_all(&root);
}

/// Its popup asks for a page, which says whose popup it is.
fn popper(root: &Path) -> StartupExtensionSpec {
    let key: Vec<u8> = (0..=255).rev().chain(100..138).collect();
    let id = extension_id(&key);
    let dir = root.join("popper").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "manifest_version": 3, "name": "Popper", "version": "1", "key": BASE64_STANDARD.encode(key),
        "action": { "default_popup": "popup.html" },
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("popup.html"), "<p>Popped<script src=popup.js></script>").unwrap();
    std::fs::write(
        dir.join("popup.js"),
        "chrome.tabs.create({ url: 'https://popper.test/' });",
    )
    .unwrap();
    StartupExtensionSpec {
        directory: dir.to_str().unwrap().into(),
        digest: extension_tree_digest(&dir).unwrap(),
        id,
    }
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_click_on_a_page_still_loading_is_for_its_profile() {
    let root = std::env::temp_dir().join(format!("ui-popper-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let site = rig::site_of(|path| {
        if path == "/slow" {
            std::thread::sleep(Duration::from_secs(2));
        }
        path.into()
    });
    let mut r = Rig::new(&root, &site);
    let popper = popper(&root);
    let id = popper.id.clone();
    r.pages.run_extensions(vec![popper], &[]);
    let slow = format!("{site}/slow");
    // The first page there is, and one beside a page of another profile.
    for profile in ["profile-default", "profile-work"] {
        let tab = r.pages.open(profile, &slow).unwrap();
        r.pages.show(&[tab]);
        r.pages.host_mut().embed_resize(tab, 800.0, 600.0, 1.0);
        r.wait(300);
        r.pages.click_extension(&id, tab);
        let whose = r.until("the popup's own page", |r| {
            let at = r.events.iter().position(|e| matches!(e, Event::Wanted { .. }))?;
            match r.events.remove(at) {
                Event::Wanted { profile, .. } => Some(profile),
                _ => None,
            }
        });
        assert_eq!(whose, profile);
        r.pages.close_popup();
        r.wait(300);
    }
    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let _ = std::fs::remove_dir_all(root);
}
