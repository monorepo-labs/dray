//! Real extensions, from the Chrome Web Store, on a real engine: no CI has either. Run as
//! `engine.rs` is.

mod rig;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ui_pages::Event;

use rig::{Rig, site};

const BLOCKER: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
const VAULT: &str = "nngceckbapebfimnlniiiahkandclblb";
/// 1Password, one of whose pages any site may show in a frame.
const FRAMED: &str = "aeblfdkhhhdcdjpifhhbdiojplfjncoa";

const ADS: &str = "Promise.all(['https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js', \
    'https://www.google-analytics.com/analytics.js', 'https://example.com/'] \
    .map(u => fetch(u, { mode: 'no-cors' }).then(() => 'loaded', () => 'blocked'))).then(r => r.join())";

fn install(r: &Rig, id: &str) {
    let shelf = r.pages.extensions();
    let link = format!("https://chromewebstore.google.com/detail/any/{id}");
    let review = shelf.fetch(&link, None).unwrap();
    eprintln!("{} {}: {:#?}", review.name, review.version, review.access);
    assert!(review.works && !review.replaces && !review.access.is_empty());
    assert!(shelf.add("another token").is_err());
    shelf.add(&review.token).unwrap();
}

fn run(r: &mut Rig) {
    let specs = r.pages.extensions().specs();
    r.pages.run_extensions(specs);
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

    said("installed, on the first page of every profile");
    install(&r, BLOCKER);
    install(&r, VAULT);
    run(&mut r);
    r.wait(500);
    r.loaded(before);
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

    said("off and on, with what it saved");
    let first = saved(&mut r, &own);
    r.pages.extensions().set(BLOCKER, false).unwrap();
    r.pages.extensions().set(VAULT, false).unwrap();
    run(&mut r);
    r.wait(500);
    r.loaded(tab);
    assert_eq!(r.eval(tab, ADS), "loaded,loaded,loaded");
    assert_eq!(saved(&mut r, &own), first);
    r.pages.extensions().set(BLOCKER, true).unwrap();
    r.pages.extensions().set(VAULT, true).unwrap();
    run(&mut r);
    r.wait(500);
    r.loaded(tab);
    assert_eq!(r.eval(tab, ADS), "blocked,blocked,loaded");
    popup(&mut r, VAULT, tab);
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
    run(&mut r);
    r.wait(500);
    r.loaded(tab);
    assert_eq!(r.eval(tab, ADS), "loaded,loaded,loaded");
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
