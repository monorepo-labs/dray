//! A page that an extension fills is kept from agents until it has moved on: read, pictured,
//! scripted and clicked all along, on a real engine. Run as `engine.rs` is.

mod rig;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use browser_extensions::{extension_id, integrity::extension_tree_digest};
use serde_json::{Value, json};
use ui_pages::Event;
use ui_pages::browser_pane::StartupExtensionSpec;

use rig::{Rig, site_of};

const WORD: &str = "made-up-Pass-1";
const READ: &str = "document.documentElement.outerHTML + location + document.title + \
    [...document.querySelectorAll('input')].map(i => i.value)";

/// Fills a form a moment after a click, as a password manager does, and those in the page's frames:
/// an agent's click reaches none from another site.
const FILLS: &str = r#"const fill = () => {
    for (const el of document.querySelectorAll("input")) {
        el.value = el.type === "password" ? "made-up-Pass-1" : "robin";
        el.dispatchEvent(new Event("input", { bubbles: true }));
    }
    for (let i = 0; i < frames.length; i++) frames[i].postMessage("fill", "*");
};
addEventListener("mousedown", () => setTimeout(fill, 300));
addEventListener("message", (e) => e.data === "fill" && fill());"#;

/// Pages that turn red and show the password as it is filled in, then send it. `/spa` moves on
/// without a new document, `/stay` never does, and `/get` puts it in the next address.
fn body(path: &str) -> String {
    let at = path.split('?').next().unwrap();
    if at == "/framed" {
        return "<iframe src=/post width=700 height=400></iframe>".into();
    }
    if at == "/across" {
        return "<iframe id=i width=700 height=400></iframe><script>\
            i.src = location.origin.replace('127.0.0.1', 'localhost') + '/post'</script>"
            .into();
    }
    if !["/post", "/get", "/spa", "/stay"].contains(&at) {
        return format!("<p>home of {at}");
    }
    let method = if at == "/get" { "get" } else { "post" };
    let sends = match at {
        "/stay" => "",
        "/spa" => {
            "f.addEventListener('submit', e => { e.preventDefault(); setTimeout(() => { \
                main.innerHTML = '<p>welcome'; document.body.style.background = '#36c'; \
                history.pushState({}, '', '/welcome') }, 300) }); \
             p.addEventListener('input', () => setTimeout(() => f.requestSubmit(), 900));"
        }
        _ => "p.addEventListener('input', () => setTimeout(() => f.requestSubmit(), 900));",
    };
    format!(
        "<div id=main><form id=f method={method} action=/home><input name=email><input id=p name=pw type=password>\
         </form><p id=seen></div><script>p.addEventListener('input', () => {{ \
         document.body.style.background = '#f00'; seen.textContent = p.value; console.log(p.value) }}); console.log('page is up'); {sends}</script>"
    )
}

/// Puts its script in the pages that are open already, as a password manager does once it is installed.
const COMES: &str = r#"chrome.tabs.query({}).then((tabs) => {
    for (const { id: tabId } of tabs) {
        chrome.scripting.executeScript({ target: { tabId }, files: ["fill.js"] }).catch(() => {});
        chrome.scripting.executeScript({ target: { tabId }, func: () => { document.body.dataset.came = 1 } }, () => {
            chrome.scripting.executeScript({ target: { tabId }, func: () => { document.body.dataset.done = 1 } });
        });
    }
});"#;

/// The extension that fills. One that `comes` does so only in the pages it finds as it starts.
fn filler(root: &Path, comes: bool) -> StartupExtensionSpec {
    let key: Vec<u8> = (0..=255).chain(u8::from(comes)..38 + u8::from(comes)).collect();
    let id = extension_id(&key);
    let dir = root.join("filler").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    let mut manifest = json!({
        "manifest_version": 3, "name": "Filler", "version": "1", "key": BASE64_STANDARD.encode(key),
    });
    if comes {
        manifest["background"] = json!({ "service_worker": "comes.js" });
        manifest["permissions"] = json!(["scripting", "tabs"]);
        manifest["host_permissions"] = json!(["<all_urls>"]);
        std::fs::write(dir.join("comes.js"), COMES).unwrap();
    } else {
        manifest["content_scripts"] = json!([{ "matches": ["<all_urls>"], "js": ["fill.js"], "all_frames": true }]);
    }
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("fill.js"), FILLS).unwrap();
    StartupExtensionSpec {
        directory: dir.to_str().unwrap().into(),
        digest: extension_tree_digest(&dir).unwrap(),
        id,
    }
}

/// Whether a picture has any of the red a filled page is.
fn red(shot: &Value) -> bool {
    let bytes = BASE64_STANDARD.decode(shot["data"].as_str().unwrap()).unwrap();
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; png.output_buffer_size().unwrap()];
    let size = png.next_frame(&mut pixels).unwrap().color_type.samples();
    pixels.chunks(size).any(|p| p[0] > 200 && p[1] < 60 && p[2] < 60)
}

/// An agent that asks all it can, over and over, without waiting for an answer.
#[derive(Default)]
struct Agent {
    asked: HashMap<u64, &'static str>,
    turns: u32,
    /// How many of each were answered, and how many refused.
    answered: HashMap<&'static str, (u32, u32)>,
    logged: u32,
}

impl Agent {
    fn ask(&mut self, r: &mut Rig, tab: u64) {
        self.turns += 1;
        let read = json!({ "expression": READ, "returnByValue": true });
        let mut calls = vec![("read", r.pages.cdp(tab, "Runtime.evaluate", read.clone()))];
        if self.turns.is_multiple_of(4) {
            calls.push((
                "picture",
                r.pages.cdp(tab, "Page.captureScreenshot", json!({ "format": "png" })),
            ));
        }
        // A script before the fill would stop it.
        if r.pages.filled(tab) {
            calls.push(("script", r.pages.run_script(tab, read)));
            let press = json!({ "type": "mousePressed", "x": 400, "y": 300, "button": "left", "clickCount": 1 });
            calls.push(("click", r.pages.cdp(tab, "Input.dispatchMouseEvent", press)));
            calls.push(("text", r.pages.cdp(tab, "Input.insertText", json!({ "text": "a" }))));
        }
        self.asked
            .extend(calls.into_iter().filter_map(|(what, call)| Some((call.ok()?, what))));
    }

    fn check(&mut self, r: &mut Rig) {
        for event in std::mem::take(&mut r.events) {
            let (call, reply) = match event {
                Event::Answered { call, reply } => (call, reply),
                Event::Said { method, params, .. } if method == "Runtime.consoleAPICalled" => {
                    self.logged += u32::from(params.to_string().contains("page is up"));
                    assert!(!params.to_string().contains(WORD), "the console got the password");
                    continue;
                }
                _ => continue,
            };
            let Some(what) = self.asked.remove(&call) else { continue };
            let count = self.answered.entry(what).or_default();
            match reply {
                Ok(value) => {
                    count.0 += 1;
                    assert!(!value.to_string().contains(WORD), "{what} got the password");
                    assert!(what != "picture" || !red(&value), "a picture of the filled page");
                }
                Err(why) => {
                    count.1 += u32::from(why.contains("password manager"));
                }
            }
        }
    }

    /// Keeps at it until `done`, and a while longer.
    fn until(&mut self, r: &mut Rig, tab: u64, what: &str, mut done: impl FnMut(&Rig) -> bool) {
        let mut after = 0;
        for _ in 0..600 {
            self.ask(r, tab);
            r.wait(15);
            self.check(r);
            after += u32::from(after > 0 || done(r));
            if after > 80 {
                return;
            }
        }
        panic!("never {what}: {:?}", self.answered);
    }
}

fn click(r: &mut Rig, tab: u64) {
    for kind in ["mousePressed", "mouseReleased"] {
        let at = json!({ "type": kind, "x": 300, "y": 500, "button": "left", "clickCount": 1 });
        r.call(tab, "Input.dispatchMouseEvent", at).unwrap();
    }
}

fn eval(r: &mut Rig, tab: u64, js: &str) -> Result<Value, String> {
    let params = json!({ "expression": js, "returnByValue": true });
    let reply = r.call(tab, "Runtime.evaluate", params)?;
    Ok(reply["result"]["value"].clone())
}

fn script(r: &mut Rig, tab: u64, js: &str) -> Result<Value, String> {
    let id = r
        .pages
        .run_script(tab, json!({ "expression": js, "returnByValue": true }))?;
    let reply = r.until("answer", |r| {
        r.events.iter().find_map(|e| match e {
            Event::Answered { call, reply } if *call == id => Some(reply.clone()),
            _ => None,
        })
    });
    Ok(reply?["result"]["value"].clone())
}

fn go(r: &mut Rig, tab: u64, url: &str) {
    r.pages.navigate(tab, url).unwrap();
    r.wait(200);
    r.loaded(tab);
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_filled_page_is_kept_from_agents() {
    let _ = env_logger::try_init();
    let root: PathBuf = std::env::temp_dir().join(format!("ui-pages-fills-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let site = site_of(body);
    let mut r = Rig::new(&root, &site);
    let spec = filler(&root, false);
    r.pages.run_extensions(vec![spec], &[]);

    for path in ["/post", "/spa", "/framed", "/across"] {
        eprintln!("-- {path}");
        let tab = r.open("profile-default", path);
        r.wait(300);
        let mut agent = Agent::default();
        click(&mut r, tab);
        agent.until(&mut r, tab, "filled", |r| r.pages.filled(tab));
        agent.until(&mut r, tab, "moved on", |r| !r.pages.filled(tab));
        eprintln!("{:?}", agent.answered);
        for (what, (_, refused)) in &agent.answered {
            assert!(*refused > 0, "{what} was never refused");
        }
        assert!(agent.logged > 0, "an ordinary line is heard");
        for what in ["read", "picture"] {
            assert!(agent.answered[what].0 > 0, "{what} worked again");
        }
        let now = eval(&mut r, tab, READ).unwrap();
        assert!(
            ["/framed", "/across"].contains(&path)
                || now
                    .as_str()
                    .unwrap()
                    .contains(if path == "/spa" { "welcome" } else { "home of" })
        );
        // A document that saw the password may keep it, however it looks now.
        let ran = script(&mut r, tab, "1");
        assert_eq!(ran.is_err(), path != "/post", "{path}: {ran:?}");

        eprintln!("-- back to it");
        r.pages.host_mut().back(tab);
        agent.until(&mut r, tab, "settled", |r| r.pages.tab(tab).is_some_and(|t| !t.loading));
        go(&mut r, tab, &format!("{site}/else"));
        assert_eq!(script(&mut r, tab, "1").unwrap(), 1);
        r.pages.close(tab);
    }

    eprintln!("-- until the person leaves, or closes it");
    let tab = r.open("profile-default", "/stay");
    click(&mut r, tab);
    let mut agent = Agent::default();
    agent.until(&mut r, tab, "filled", |r| r.pages.filled(tab));
    r.wait(1500);
    assert!(eval(&mut r, tab, "1").unwrap_err().contains("password manager"));
    let other = r.open("profile-default", "/other");
    assert_eq!(script(&mut r, other, "1").unwrap(), 1, "another tab is not kept");
    go(&mut r, tab, &format!("{site}/else"));
    assert_eq!(eval(&mut r, tab, "1").unwrap(), 1);

    eprintln!("-- a form that puts it in the address");
    r.pages.show(&[tab]);
    go(&mut r, tab, &format!("{site}/get"));
    click(&mut r, tab);
    agent.until(&mut r, tab, "sent", |r| {
        r.pages.tab(tab).is_some_and(|t| t.url.contains("pw=") && !t.loading)
    });
    r.wait(500);
    assert!(r.pages.filled(tab));
    assert!(eval(&mut r, tab, "location.href").is_err());

    eprintln!("-- nothing is filled beside an agent's script");
    let tab = r.open("profile-default", "/stay");
    script(&mut r, tab, "setInterval(() => window.got ||= p.value, 1)").unwrap();
    click(&mut r, tab);
    r.until("a refusal", |r| {
        r.events.contains(&Event::Unfilled { tab }).then_some(())
    });
    r.wait(500);
    assert!(!r.pages.filled(tab));
    assert_eq!(eval(&mut r, tab, "p.value + window.got").unwrap(), "");
    r.pages.reload(tab, false);
    r.wait(300);
    r.loaded(tab);
    click(&mut r, tab);
    r.until("a fill", |r| r.pages.filled(tab).then_some(()));

    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let _ = std::fs::remove_dir_all(root);
}

/// Whether a page is filled by a click, with an agent at it all along.
fn fills(r: &mut Rig, tab: u64) {
    r.pages.show(&[tab]);
    click(r, tab);
    let mut agent = Agent::default();
    agent.until(r, tab, "filled", |r| r.pages.filled(tab));
    assert!(r.pages.filled(tab));
    assert!(agent.answered["read"].1 > 0 && agent.answered["picture"].1 > 0);
}

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn an_open_page_is_kept_from_agents_too() {
    let _ = env_logger::try_init();
    let root: PathBuf = std::env::temp_dir().join(format!("ui-pages-comes-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let site = site_of(body);
    let mut r = Rig::new(&root, &site);
    let [first, second, scripted] = [(); 3].map(|()| r.open("profile-default", "/stay"));
    script(&mut r, scripted, "setInterval(() => window.got ||= p.value, 1)").unwrap();

    eprintln!("-- an extension comes, and puts its script in them");
    let spec = filler(&root, true);
    r.pages.run_extensions(vec![spec.clone()], &[]);
    for tab in [first, second, scripted] {
        r.until("its script", |r| {
            let there = eval(r, tab, "document.body.dataset.came + document.body.dataset.done");
            (there.unwrap() == "11").then_some(())
        });
    }
    fills(&mut r, first);
    r.pages.show(&[scripted]);
    click(&mut r, scripted);
    r.until("a refusal", |r| {
        r.events.contains(&Event::Unfilled { tab: scripted }).then_some(())
    });
    r.wait(500);
    assert_eq!(eval(&mut r, scripted, "p.value + window.got").unwrap(), "");

    eprintln!("-- it is turned off, and what it left in them stays");
    r.pages.run_extensions(Vec::new(), &[spec.id.clone()]);
    r.wait(2000);
    assert!(eval(&mut r, first, "1").unwrap_err().contains("password manager"));
    fills(&mut r, second);
    go(&mut r, second, &format!("{site}/else"));
    assert_eq!(script(&mut r, second, "1").unwrap(), 1);

    eprintln!("-- and on again");
    go(&mut r, second, &format!("{site}/stay"));
    r.pages.run_extensions(vec![spec.clone()], &[]);
    r.until("its script", |r| {
        (eval(r, second, "document.body.dataset.done").unwrap() == "1").then_some(())
    });
    fills(&mut r, second);
    assert!(eval(&mut r, first, "1").unwrap_err().contains("password manager"));

    eprintln!("-- new files of it");
    go(&mut r, second, &format!("{site}/stay"));
    let dir = Path::new(&spec.directory);
    std::fs::write(dir.join("comes.js"), COMES.replace("done = 1", "done = 2")).unwrap();
    let spec = StartupExtensionSpec {
        digest: extension_tree_digest(dir).unwrap(),
        ..spec
    };
    r.pages.run_extensions(vec![spec], &[]);
    r.until("the new script", |r| {
        (eval(r, second, "document.body.dataset.done").unwrap() == "2").then_some(())
    });
    fills(&mut r, second);

    eprintln!("-- a page's own calls don't change what runs");
    let other = r.open("profile-default", "/other");
    let none = json!({ "dray": { "op": "extensions", "on": [], "off": [] } });
    assert!(r.pages.cdp(other, "Page.getLayoutMetrics", none).is_err());

    r.pages.host_mut().shutdown_sidecar();
    drop(r);
    let _ = std::fs::remove_dir_all(root);
}
