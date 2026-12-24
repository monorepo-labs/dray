//! In-memory stand-ins for Boat, Instabox, Agent37 and E2B, shaped as each
//! one's docs say its API answers, for the contract test every provider
//! passes. A sandbox is a temporary folder: commands run there with bash as
//! the sandbox's home, so a file written through one call is read by the
//! next, and a snapshot or a fork is a copy of the folder.

use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const KEY: &str = "sk_test_key";

#[derive(Default)]
struct World {
    root: PathBuf,
    next: u64,
    /// Sandbox id → its state and how many reads until it runs.
    boxes: HashMap<String, (String, u32)>,
    /// Boat's `ttlSeconds` as each PATCH set it, by sandbox, in order.
    ttls: HashMap<String, Vec<u64>>,
    /// Agent37 calls already answered once with a passing refusal.
    passed: std::collections::HashSet<String>,
    /// Snapshot name → its id and the folder it copied.
    snapshots: HashMap<String, String>,
    /// What each create or fork answered, by provider and idempotency key.
    answered: HashMap<String, (u16, Bytes)>,
    /// Agent37's metadata on each fork.
    tags: HashMap<String, Value>,
    /// The next call each [`Fault`] is for.
    faults: Vec<(String, String, Fault, Gate)>,
}

/// What goes wrong with one call.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum Fault {
    /// Done, and its answer never arrives.
    Lost,
    /// Refused, and not done.
    Refused,
    /// Done once let go.
    HeldBefore,
    /// Done at once, answered once let go.
    HeldAfter,
}

/// One faulted call: `met` once it is there, let go by `go`.
#[derive(Clone, Default)]
pub struct Gate {
    pub met: Arc<tokio::sync::Notify>,
    pub go: Arc<tokio::sync::Notify>,
}

#[allow(dead_code)]
impl Gate {
    pub async fn reached(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(20), self.met.notified()).await.expect("the call never came");
    }

    pub fn release(&self) {
        self.go.notify_one();
    }
}

#[derive(Clone)]
pub struct Fake {
    world: Arc<Mutex<World>>,
    pub url: String,
}

impl Fake {
    pub fn home(&self, id: &str) -> PathBuf {
        self.world.lock().unwrap().root.join("boxes").join(id)
    }

    /// Has the next `method` call whose path ends in `path` go wrong as `fault`.
    #[allow(dead_code)]
    pub fn fault(&self, method: &str, path: &str, fault: Fault) -> Gate {
        let gate = Gate::default();
        self.world.lock().unwrap().faults.push((method.into(), path.into(), fault, gate.clone()));
        gate
    }

    /// Holds the next `METHOD /path` until released, before it does anything.
    #[allow(dead_code)]
    pub fn hold(&self, call: &str) -> Gate {
        let (method, path) = call.split_once(' ').unwrap();
        self.fault(method, path, Fault::HeldBefore)
    }

    /// A running sandbox on `prefix`'s account.
    #[allow(dead_code)]
    pub fn make(&self, prefix: &str) -> String {
        self.sandbox(prefix, "running")
    }

    /// A new sandbox under `prefix`, already in `state`.
    #[allow(dead_code)]
    pub fn sandbox(&self, prefix: &str, state: &str) -> String {
        let mut world = self.world.lock().unwrap();
        let id = make(&mut world, prefix, None);
        set(&mut world, &id, state);
        id
    }

    /// Every sandbox there is and its state, across providers.
    #[allow(dead_code)]
    pub fn boxes(&self) -> std::collections::BTreeMap<String, String> {
        self.world.lock().unwrap().boxes.iter().map(|(id, (state, _))| (id.clone(), state.clone())).collect()
    }

    #[allow(dead_code)]
    pub fn put(&self, id: &str, state: &str) {
        set(&mut self.world.lock().unwrap(), id, state);
    }

    #[allow(dead_code)]
    pub fn drop_box(&self, id: &str) {
        remove(&mut self.world.lock().unwrap(), id);
    }

    #[allow(dead_code)]
    pub fn snapshots(&self) -> Vec<String> {
        self.world.lock().unwrap().snapshots.keys().cloned().collect()
    }

    /// A saved snapshot of sandbox `from`.
    #[allow(dead_code)]
    pub fn put_snapshot(&self, name: &str, from: &str) {
        snapshot(&mut self.world.lock().unwrap(), from, name);
    }

    #[allow(dead_code)]
    /// The timers set on Boat sandbox `id` since last asked.
    pub fn take_ttls(&self, id: &str) -> Vec<u64> {
        self.world.lock().unwrap().ttls.remove(id).unwrap_or_default()
    }
}

/// Starts the fake on a free port, every provider under its own prefix:
/// `/boat`, `/instabox`, `/agent37`, `/agent37sb` (its command host), `/e2b`
/// and `/envd` (E2B's in-sandbox daemon).
pub async fn start() -> Fake {
    let root = std::env::temp_dir().join(format!("dray-fake-sandboxes-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(root.join("boxes")).unwrap();
    std::fs::create_dir_all(root.join("snapshots")).unwrap();
    #[cfg(unix)]
    HELD.get_or_init(stubs_hold).await;
    let world = Arc::new(Mutex::new(World { root, ..Default::default() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let served = world.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { return };
            let world = served.clone();
            tokio::spawn(async move {
                let service = hyper::service::service_fn(move |req| {
                    let world = world.clone();
                    async move {
                        let said = handle(&world, req).await;
                        match said.status().as_u16() {
                            NO_ANSWER => Err(std::io::Error::other("hung up")),
                            _ => Ok(said),
                        }
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    Fake { world, url }
}

/// A status that hangs up on the caller instead: the call done, its answer lost.
const NO_ANSWER: u16 = 599;

fn answer(status: u16, body: Value) -> Response<http_body_util::Full<Bytes>> {
    Response::builder()
        .status(StatusCode::from_u16(status).unwrap())
        .header("Content-Type", "application/json")
        .body(http_body_util::Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

fn raw(body: Vec<u8>) -> Response<http_body_util::Full<Bytes>> {
    Response::builder().status(200).body(http_body_util::Full::new(Bytes::from(body))).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Programs a machine's scripts call that act on the whole host, each a
/// no-op here, first on `PATH` in every shell: [`path`] and [`PROFILE`]. The
/// test host is a real Dray server's: a seed's `systemctl --user restart dray`
/// reached its user manager and restarted the server under every session on
/// it, and `pkill -x dray-serve` killed it.
fn stubs() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("dray-fake-stubs-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        // `pgrep` finds nothing: the host's own dray-serve is no machine's.
        // A test whose machines do have a server says so, or every wake waits
        // half a minute for one: `run` hands it on.
        let pgrep = "#!/bin/sh\n[ -n \"$DRAY_FAKE_SERVES\" ] || exit 1\ncase \"$*\" in *dray-serve*) [ ! -e \"$HOME/.fake-stopped\" ]; exit ;; esac\nexit 1\n";
        for (name, exit) in [("systemctl", 0), ("loginctl", 0), ("killall", 0), ("dray", 0), ("dray-serve", 0), ("sudo", 0)] {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\nexit {exit}\n")).unwrap();
            make_executable(&path);
        }
        // gh as far as a clone goes: a login in its own file, or in a keyring
        // only a session bus reaches, and a refusal of any repo named private.
        for (name, script) in [("pgrep", pgrep), ("pkill", "#!/bin/sh\ncase \"$*\" in *dray-serve*) touch \"$HOME/.fake-stopped\" ;; esac\n"), ("gh", GH), ("dbus-run-session", "#!/bin/sh\nshift\nFAKE_BUS=1 exec \"$@\"\n")] {
            let path = dir.join(name);
            std::fs::write(&path, script).unwrap();
            make_executable(&path);
        }
        // macOS ships no `setsid`, which a detached exec's line starts with:
        // there it just runs the command. A host with one keeps its own.
        if !on_path("setsid") {
            let path = dir.join("setsid");
            std::fs::write(&path, "#!/bin/sh\nexec \"$@\"\n").unwrap();
            make_executable(&path);
        }
        dir
    })
}

/// The `PATH` a sandbox's commands get.
fn path() -> String {
    format!("{}:{}", stubs().display(), std::env::var("PATH").unwrap_or_default())
}

/// What a login shell in a sandbox reads after `/etc/profile`, which on a Mac
/// (`path_helper`) puts the system's folders ahead of whatever `PATH` it was
/// given: the host's `pkill` was run in place of the stub.
const PROFILE: &str = ".bash_profile";

fn write_profile(home: &Path) {
    let text = format!("[ -r ~/.profile ] && . ~/.profile\nexport PATH='{}':\"$PATH\"\n", path());
    std::fs::write(home.join(PROFILE), text).unwrap();
}

#[cfg(unix)]
static HELD: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

/// Fails before any test runs a command if a shell one could start finds the
/// host's `pkill` or another program [`stubs`] stands in for. Login shells are
/// also started with the system's folders first, as a Mac leaves them.
#[cfg(unix)]
async fn stubs_hold() {
    let home = std::env::temp_dir().join(format!("dray-fake-shells-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&home).unwrap();
    write_profile(&home);
    let mut want: Vec<String> = std::fs::read_dir(stubs()).unwrap().flatten().map(|f| f.path().display().to_string()).collect();
    want.sort();
    let names: Vec<&str> = want.iter().filter_map(|path| path.rsplit('/').next()).collect();
    let ask = format!("for p in {}; do command -v $p; done", names.join(" "));
    std::fs::write(home.join("ask.sh"), &ask).unwrap();
    let given = json!({});
    let system_first = json!({ "PATH": format!("/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:{}", path()) });
    let nested = format!("bash -lc '{ask}'");
    let shells: [(&[&str], &str, &Value); 9] = [
        (&["bash", "-c", &ask], "", &given),
        (&["sh", "-c", &ask], "", &given),
        (&["bash", "-lc", &ask], "", &given),
        (&["bash", "-lc", &ask], "", &system_first),
        (&["bash", "-l", "-s"], &ask, &system_first),
        (&["bash", "-l", "ask.sh"], "", &system_first),
        (&["bash", "-lc", "bash ask.sh"], "", &system_first),
        (&["bash", "-lc", &nested], "", &system_first),
        (&["sh", "-c", &nested], "", &system_first),
    ];
    for (argv, stdin, env) in shells {
        let args: Vec<String> = argv[1..].iter().map(|a| a.to_string()).collect();
        let (_, found) = run(&home, argv[0], &args, stdin, env, false).await;
        assert_eq!(found.lines().collect::<Vec<_>>(), want, "{argv:?} reaches the host's own programs, not the stubs");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Windows has no mode bit to set; without this the test build failed there.
fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Runs `command` through `program` with the sandbox's folder as its home.
async fn run(home: &Path, program: &str, args: &[String], stdin: &str, env: &Value, detached: bool) -> (i64, String) {
    use tokio::io::AsyncWriteExt;
    let mut command = tokio::process::Command::new(program);
    // DRAY_RELAY_OFF: relay.py exits at once rather than listen on this machine.
    // A runtime dir with no manager in it: a real systemctl reached here anyway
    // still finds no user manager to act on.
    command.args(args).env_clear().env("DRAY_RELAY_OFF", "1").env("XDG_RUNTIME_DIR", stubs().join("no-runtime"));
    command.env("HOME", home).env("PATH", path()).current_dir(home);
    if let Some(serves) = std::env::var_os("DRAY_FAKE_SERVES") {
        command.env("DRAY_FAKE_SERVES", serves);
    }
    if let Some(vars) = env.as_object() {
        for (k, v) in vars {
            command.env(k, v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
        }
    }
    command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = command.spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(stdin.as_bytes()).await.unwrap();
    drop(input);
    if detached {
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        return (0, String::new());
    }
    let out = child.wait_with_output().await.unwrap();
    (i64::from(out.status.code().unwrap_or(-1)), String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Makes a sandbox, from a snapshot's folder where `from` names one.
fn make(world: &mut World, prefix: &str, from: Option<&str>) -> String {
    world.next += 1;
    let id = match prefix {
        "boat" => format!("bx_{:08}", world.next),
        "instabox" => format!("m_{:026}", world.next),
        "agent37" => format!("{:010}", world.next),
        _ => format!("e2bbox{:06}", world.next),
    };
    let home = world.root.join("boxes").join(&id);
    match from.and_then(|name| world.snapshots.get(name).cloned()) {
        Some(snapshot) => copy_dir(&world.root.join("snapshots").join(snapshot), &home),
        None => std::fs::create_dir_all(&home).unwrap(),
    }
    write_profile(&home);
    // Starting for one read, then running: callers must wait for it.
    world.boxes.insert(id.clone(), ("starting".into(), 1));
    id
}

fn fork(world: &mut World, prefix: &str, source: &str) -> Option<String> {
    let from = world.root.join("boxes").join(source);
    if !from.exists() {
        return None;
    }
    let id = make(world, prefix, None);
    copy_dir(&from, &world.root.join("boxes").join(&id));
    Some(id)
}

const GH: &str = r#"#!/bin/sh
hosts="$HOME/.config/gh/hosts.yml"
case "$1 $2" in
  "auth token")
    grep -q oauth_token "$hosts" 2>/dev/null && { sed -n 's/.*oauth_token: //p' "$hosts"; exit 0; }
    [ -n "$FAKE_BUS" ] && cat "$HOME/.fake-keyring" 2>/dev/null && exit 0
    echo "no oauth token found for github.com" >&2; exit 1 ;;
  "auth login") read -r t; case " $* " in *" --insecure-storage "*) printf 'github.com:\n    oauth_token: %s\n' "$t" >"$hosts" ;; esac ;;
  "repo clone")
    case "$3" in *private*) echo "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2; exit 1 ;; esac
    exec git clone -q "https://github.com/$3.git" "$4" ;;
esac
"#;

/// Whether this is the first `call`, for one a fake refuses in passing.
fn first(world: &Arc<Mutex<World>>, call: String) -> bool {
    world.lock().unwrap().passed.insert(call)
}

fn snapshot(world: &mut World, source: &str, name: &str) {
    world.next += 1;
    let id = format!("sn_{}", world.next);
    copy_dir(&world.root.join("boxes").join(source), &world.root.join("snapshots").join(&id));
    world.snapshots.insert(name.into(), id);
}

/// A sandbox's state on reading it: starting turns running after its reads.
fn state(world: &mut World, id: &str) -> Option<String> {
    let entry = world.boxes.get_mut(id)?;
    if entry.0 == "starting" {
        if entry.1 == 0 {
            entry.0 = "running".into();
        } else {
            entry.1 -= 1;
        }
    }
    Some(entry.0.clone())
}

fn set(world: &mut World, id: &str, to: &str) -> bool {
    match world.boxes.get_mut(id) {
        Some(entry) => {
            entry.0 = to.into();
            true
        }
        None => false,
    }
}

fn remove(world: &mut World, id: &str) -> bool {
    let gone = world.boxes.remove(id).is_some();
    let _ = std::fs::remove_dir_all(world.root.join("boxes").join(id));
    gone
}

/// [`answered`] with any [`Fault`] set for the call.
async fn handle(world: &Arc<Mutex<World>>, req: Request<Incoming>) -> Response<http_body_util::Full<Bytes>> {
    let fault = {
        let mut w = world.lock().unwrap();
        let (method, path) = (req.method().as_str(), req.uri().path());
        w.faults.iter().position(|(m, p, ..)| *m == method && path.ends_with(p.as_str())).map(|at| w.faults.remove(at))
    };
    let Some((.., fault, gate)) = fault else { return answered(world, req).await };
    // In a task of its own: a caller hanging up doesn't stop a provider.
    let world = world.clone();
    let run = tokio::spawn(async move {
        if fault == Fault::HeldBefore {
            gate.met.notify_one();
            gate.go.notified().await;
        }
        if fault == Fault::Refused {
            gate.met.notify_one();
            return answer(400, json!({ "code": "refused", "message": "Not now" }));
        }
        let said = answered(&world, req).await;
        if fault != Fault::HeldBefore {
            gate.met.notify_one();
        }
        if fault == Fault::HeldAfter {
            gate.go.notified().await;
        }
        if fault == Fault::Lost { answer(NO_ANSWER, json!({})) } else { said }
    });
    run.await.unwrap()
}

/// [`route`], answering a create or fork asked for again under its key as the
/// first time, where the provider keeps one.
async fn answered(world: &Arc<Mutex<World>>, req: Request<Incoming>) -> Response<http_body_util::Full<Bytes>> {
    use http_body_util::BodyExt;
    let path = req.uri().path();
    let makes = path.ends_with("/fork") || ["/boat/sandboxes", "/instabox/v1/machines", "/agent37/instances", "/e2b/v2/sandboxes"].contains(&path);
    let key = req.headers().get("idempotency-key").and_then(|k| k.to_str().ok()).filter(|_| makes && req.method() == "POST");
    // Agent37's docs give its fork none.
    let key = key.filter(|_| !path.starts_with("/agent37/instances/")).map(|k| format!("{} {k}", path.split('/').nth(1).unwrap()));
    let Some(key) = key else { return route(world, req).await };
    if let Some((status, body)) = world.lock().unwrap().answered.get(&key) {
        return Response::builder().status(*status).header("Content-Type", "application/json").body(http_body_util::Full::new(body.clone())).unwrap();
    }
    let said = route(world, req).await;
    let (parts, body) = said.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    if parts.status.is_success() {
        world.lock().unwrap().answered.insert(key, (parts.status.as_u16(), body.clone()));
    }
    Response::from_parts(parts, http_body_util::Full::new(body))
}

async fn route(world: &Arc<Mutex<World>>, req: Request<Incoming>) -> Response<http_body_util::Full<Bytes>> {
    use http_body_util::BodyExt;
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let (bearer, api_key, a37_key, confirm_boat, confirm_ibx, idempotency) = (
        header("authorization"),
        header("x-api-key"),
        header("x-agent37-key"),
        header("x-ascii-confirm-delete"),
        header("x-confirm-delete"),
        header("idempotency-key"),
    );
    let (envd_box, envd_token) = (header("e2b-sandbox-id"), header("x-access-token"));
    let bytes = req.into_body().collect().await.map(|b| b.to_bytes()).unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let (prefix, rest) = (parts[0], &parts[1..]);
    let home = |id: &str| world.lock().unwrap().root.join("boxes").join(id);

    match prefix {
        // GitHub to a clone with no login it takes: git then asks for one.
        "github" => {
            let mut said = answer(401, Value::Null);
            said.headers_mut().insert("WWW-Authenticate", hyper::header::HeaderValue::from_static("Basic realm=\"GitHub\""));
            said
        }
        "boat" => {
            if bearer != format!("Bearer {KEY}") {
                return answer(401, json!({ "code": "unauthorized", "message": "Bad key" }));
            }
            let sandbox = |w: &mut World, id: &str| {
                state(w, id).map(|s| {
                    let s = if s == "stopped" { "archived".to_string() } else if s == "running" { "ready".into() } else { "provisioning".into() };
                    json!({ "sandbox": { "id": id, "state": s, "subdomain": format!("s{id}") } })
                })
            };
            match (method.as_str(), rest) {
                ("GET", ["me"]) => answer(200, json!({ "user": { "login": "reader" } })),
                ("GET", ["limits"]) => answer(
                    200,
                    json!({ "machineTypes": [{ "type": "small", "available": true }, { "type": "default", "available": true }],
                            "features": [{ "key": "savedSnapshots", "available": true }] }),
                ),
                ("GET", ["sandboxes"]) => answer(200, json!({ "sandboxes": [] })),
                // A type the limits above don't start, refused as Boat does.
                ("POST", ["sandboxes"] | ["sandboxes", _, "fork" | "resume"]) if !matches!(body["type"].as_str(), None | Some("small" | "default")) => {
                    answer(403, json!({ "code": "machine_class_plan_required", "message": "needs a larger plan" }))
                }
                ("POST", ["sandboxes"]) => {
                    let mut w = world.lock().unwrap();
                    let id = make(&mut w, "boat", body["from"].as_str());
                    let dir = w.root.join("boxes").join(&id);
                    for f in body["files"].as_array().into_iter().flatten() {
                        let path = dir.join(f["path"].as_str().unwrap());
                        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                        std::fs::write(path, f["content"].as_str().unwrap()).unwrap();
                    }
                    answer(201, json!({ "sandbox": { "id": id, "state": "provisioning" } }))
                }
                ("GET", ["sandboxes", id]) => match sandbox(&mut world.lock().unwrap(), id) {
                    Some(s) => answer(200, s),
                    None => answer(404, json!({ "code": "not_found", "message": "No such sandbox" })),
                },
                ("PATCH", ["sandboxes", id]) => {
                    if let Some(ttl) = body["ttlSeconds"].as_u64() {
                        world.lock().unwrap().ttls.entry(id.to_string()).or_default().push(ttl);
                    }
                    answer(200, json!({}))
                }
                ("POST", ["sandboxes", _, "host"]) => answer(200, json!({})),
                ("POST", ["sandboxes", id, "stop"]) => answer(if set(&mut world.lock().unwrap(), id, "stopped") { 200 } else { 404 }, json!({})),
                ("POST", ["sandboxes", id, "resume"]) => answer(if set(&mut world.lock().unwrap(), id, "running") { 200 } else { 404 }, json!({})),
                ("DELETE", ["sandboxes", id]) if confirm_boat != *id => answer(400, json!({ "code": "confirm", "message": "Confirm" })),
                ("DELETE", ["sandboxes", id]) => match remove(&mut world.lock().unwrap(), id) {
                    true => answer(200, json!({})),
                    false => answer(404, json!({ "code": "not_found", "message": "gone" })),
                },
                ("POST", ["sandboxes", id, "fork"]) => match fork(&mut world.lock().unwrap(), "boat", id) {
                    Some(new) => answer(201, json!({ "id": new })),
                    None => answer(404, json!({ "code": "not_found", "message": "gone" })),
                },
                ("POST", ["sandboxes", id, "commands"]) => {
                    let command = body["command"].as_str().unwrap_or_default().to_string();
                    let detached = body["detached"].as_bool().unwrap_or(false);
                    let (exit, stdout) = run(&home(id), "bash", &["-c".into(), command], body["stdin"].as_str().unwrap_or_default(), &body["env"], detached).await;
                    answer(200, json!({ "exitCode": exit, "stdout": stdout }))
                }
                ("POST", ["saved-snapshots"]) => {
                    let mut w = world.lock().unwrap();
                    let name = body["name"].as_str().unwrap();
                    // Measured: a name Boat holds answers done and keeps the first.
                    if !w.snapshots.contains_key(name) {
                        snapshot(&mut w, body["sandboxId"].as_str().unwrap(), name);
                    }
                    answer(201, json!({ "snapshot": { "status": "pending" } }))
                }
                ("GET", ["saved-snapshots", name]) => match world.lock().unwrap().snapshots.contains_key(*name) {
                    true => answer(200, json!({ "snapshot": { "name": name, "status": "ready" } })),
                    false => answer(404, json!({ "code": "not_found", "message": "none" })),
                },
                ("DELETE", ["saved-snapshots", name]) => match world.lock().unwrap().snapshots.remove(*name) {
                    Some(_) => answer(200, json!({})),
                    None => answer(404, json!({ "code": "not_found", "message": "none" })),
                },
                _ => answer(404, json!({ "code": "not_found", "message": format!("no route {method} {path}") })),
            }
        }
        "instabox" => {
            if api_key != KEY {
                return answer(401, json!({ "error": { "code": "invalid_key", "message": "bad key" } }));
            }
            if method != "GET" && idempotency.is_empty() {
                return answer(400, json!({ "error": { "code": "missing_idempotency_key", "message": "Idempotency-Key" } }));
            }
            let op = |id: &str| json!({ "id": format!("op_{id}"), "machineId": id, "state": "succeeded" });
            let machine = |w: &mut World, id: &str| {
                state(w, id).map(|s| {
                    let s = match s.as_str() {
                        "stopped" => "suspended",
                        "halted" => "stopped",
                        "starting" => "starting",
                        _ => "running",
                    };
                    json!({ "id": id, "state": s })
                })
            };
            match (method.as_str(), rest) {
                ("GET", ["v1", "me"]) => answer(
                    200,
                    json!({ "login": "reader", "allowedSpecs": [{ "vcpus": 4, "memMiB": 8192 }, { "vcpus": 2, "memMiB": 4096 }] }),
                ),
                ("GET", ["v1", "machines"]) => answer(200, json!({ "machines": [], "nextCursor": null })),
                ("POST", ["v1", "machines"]) => {
                    let mut w = world.lock().unwrap();
                    let from = body["snapshotId"].as_str().and_then(|sid| w.snapshots.iter().find(|(_, v)| *v == sid).map(|(k, _)| k.clone()));
                    let id = make(&mut w, "instabox", from.as_deref());
                    answer(202, json!({ "id": format!("op_{id}"), "machineId": id, "state": "running" }))
                }
                ("GET", ["v1", "operations", op_id]) => answer(200, op(op_id.trim_start_matches("op_"))),
                ("GET", ["v1", "machines", id]) => match machine(&mut world.lock().unwrap(), id) {
                    Some(m) => answer(200, m),
                    None => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                ("PATCH", ["v1", "machines", id]) => {
                    let mut w = world.lock().unwrap();
                    let resizes = !body["vcpus"].is_null() || !body["memMiB"].is_null();
                    match state(&mut w, id).as_deref() {
                        Some("halted") | None => answer(200, json!({})),
                        Some(_) if resizes => answer(409, json!({ "error": { "code": "operation_conflict", "message": "stop it first" } })),
                        Some(_) => answer(200, json!({})),
                    }
                }
                ("POST", ["v1", "machines", id, "stop"]) => {
                    set(&mut world.lock().unwrap(), id, "halted");
                    answer(202, op(id))
                }
                ("POST", ["v1", "machines", id, "ports"]) => answer(201, json!({ "url": format!("https://7317-{id}.instabox.test"), "access": "public" })),
                ("POST", ["v1", "machines", id, "suspend"]) => {
                    set(&mut world.lock().unwrap(), id, "stopped");
                    answer(202, op(id))
                }
                ("POST", ["v1", "machines", id, "start"]) => {
                    set(&mut world.lock().unwrap(), id, "running");
                    answer(202, op(id))
                }
                ("DELETE", ["v1", "machines", id]) if confirm_ibx != *id => answer(400, json!({ "error": { "code": "confirm", "message": "confirm" } })),
                ("DELETE", ["v1", "machines", id]) => match remove(&mut world.lock().unwrap(), id) {
                    true => answer(202, op(id)),
                    false => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                ("POST", ["v1", "machines", id, "fork"]) => {
                    let mut w = world.lock().unwrap();
                    if state(&mut w, id).as_deref() == Some("stopped") {
                        return answer(409, json!({ "error": { "code": "conflict", "message": "sandbox is suspended; resume it, then fork" } }));
                    }
                    match fork(&mut w, "instabox", id) {
                        Some(new) => answer(202, json!({ "id": format!("op_{new}"), "machineId": new, "state": "queued" })),
                        None => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                    }
                }
                ("POST", ["v1", "machines", id, "exec"]) => {
                    if body["noHistory"] != json!(true) {
                        return answer(400, json!({ "error": { "code": "bad_request", "message": "history" } }));
                    }
                    let argv: Vec<String> = body["argv"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
                    let (exit, stdout) = run(&home(id), &argv[0], &argv[1..], body["stdin"].as_str().unwrap_or_default(), &body["envs"], false).await;
                    answer(200, json!({ "exitCode": exit, "stdout": stdout }))
                }
                ("PUT", ["v1", "machines", _, "activity-leases", _]) => answer(200, json!({})),
                ("POST", ["v1", "machines", id, "snapshots"]) => {
                    snapshot(&mut world.lock().unwrap(), id, body["name"].as_str().unwrap());
                    answer(201, json!({ "status": "pending" }))
                }
                ("GET", ["v1", "snapshots"]) => {
                    let all: Vec<Value> = world.lock().unwrap().snapshots.iter().map(|(name, id)| json!({ "id": id, "name": name, "status": "ready" })).collect();
                    answer(200, json!({ "snapshots": all }))
                }
                ("DELETE", ["v1", "snapshots", sid]) if confirm_ibx != *sid => answer(400, json!({ "error": { "code": "confirm", "message": "confirm" } })),
                ("DELETE", ["v1", "snapshots", sid]) => {
                    world.lock().unwrap().snapshots.retain(|_, v| v != sid);
                    answer(204, json!({}))
                }
                _ => answer(404, json!({ "error": { "code": "not_found", "message": format!("no route {method} {path}") } })),
            }
        }
        "agent37" => {
            if bearer != format!("Bearer {KEY}") {
                return answer(401, json!({ "error": { "code": "invalid_api_key", "message": "bad key" } }));
            }
            let instance = |w: &mut World, id: &str| {
                state(w, id).map(|s| {
                    let s = match s.as_str() {
                        "stopped" => "sleeping",
                        "starting" => "provisioning",
                        _ => "running",
                    };
                    json!({ "id": id, "status": s, "public_ports": [{ "port": 7318, "url": format!("https://slug{id}.agent37.test") }] })
                })
            };
            match (method.as_str(), rest) {
                ("GET", ["billing"]) => answer(200, json!({ "balance_usd": 5, "tier": "free" })),
                ("GET", ["instances"]) => {
                    let w = world.lock().unwrap();
                    let data: Vec<Value> = w.tags.iter().filter(|(id, _)| w.boxes.contains_key(*id)).map(|(id, tag)| json!({ "id": id, "metadata": tag })).collect();
                    answer(200, json!({ "data": data }))
                }
                ("POST", ["instances"]) => {
                    if body["public_ports"][0]["port"] != json!(7318) || body["resources"]["cpu"].is_null() {
                        return answer(400, json!({ "error": { "code": "invalid_request", "message": "ports and resources" } }));
                    }
                    let mut w = world.lock().unwrap();
                    let from = body["template"].as_str().filter(|t| w.snapshots.contains_key(*t)).map(str::to_string);
                    if from.is_some() && !body["type"].is_null() {
                        return answer(400, json!({ "error": { "code": "invalid_request", "message": "type is the template's" } }));
                    }
                    let id = make(&mut w, "agent37", from.as_deref());
                    answer(202, json!({ "id": id, "status": "provisioning" }))
                }
                ("GET", ["instances", id]) => match instance(&mut world.lock().unwrap(), id) {
                    Some(i) => answer(200, i),
                    None => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                ("POST", ["instances", id, "sleep"]) => {
                    set(&mut world.lock().unwrap(), id, "stopped");
                    answer(200, json!({ "id": id, "status": "sleeping" }))
                }
                ("POST", ["instances", id, "start"]) => {
                    set(&mut world.lock().unwrap(), id, "running");
                    answer(200, json!({ "id": id, "status": "running" }))
                }
                ("POST", ["instances", id, "resize"]) => {
                    if body["cpu"].is_null() || body["memory"].is_null() {
                        return answer(400, json!({ "error": { "code": "invalid_request", "message": "a shape" } }));
                    }
                    match set(&mut world.lock().unwrap(), id, "starting") {
                        true => answer(200, json!({ "id": id, "status": "running", "resources": body })),
                        false => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                    }
                }
                ("DELETE", ["instances", id]) => match remove(&mut world.lock().unwrap(), id) {
                    true => answer(200, json!({ "id": id, "deleted": true })),
                    false => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                ("POST", ["instances", id, "fork"]) => {
                    let mut w = world.lock().unwrap();
                    match fork(&mut w, "agent37", id) {
                        Some(new) => {
                            w.tags.insert(new.clone(), body["metadata"].clone());
                            answer(201, json!({ "id": new, "status": "running" }))
                        }
                        None => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                    }
                }
                ("POST", ["instances", id, "snapshot"]) if first(world, format!("snapshot {id}")) => {
                    answer(409, json!({ "error": { "code": "try_again", "message": "The instance is being updated." } }))
                }
                ("POST", ["instances", id, "snapshot"]) => {
                    let name = body["name"].as_str().unwrap();
                    if !name.chars().next().is_some_and(|c| c.is_ascii_lowercase()) || name.len() > 63 {
                        return answer(400, json!({ "error": { "code": "invalid_request", "message": "name" } }));
                    }
                    snapshot(&mut world.lock().unwrap(), id, name);
                    if name.starts_with("dray-base-") && first(world, "agent37's first base save".into()) {
                        return answer(NO_ANSWER, json!({}));
                    }
                    answer(201, json!({ "name": name, "status": "saving" }))
                }
                ("GET", ["templates", name]) => match world.lock().unwrap().snapshots.contains_key(*name) {
                    true => answer(200, json!({ "name": name, "status": "ready" })),
                    false => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                ("DELETE", ["templates", name]) => match world.lock().unwrap().snapshots.remove(*name) {
                    Some(_) => answer(200, json!({ "name": name, "deleted": true })),
                    None => answer(404, json!({ "error": { "code": "not_found", "message": "none" } })),
                },
                _ => answer(404, json!({ "error": { "code": "not_found", "message": format!("no route {method} {path}") } })),
            }
        }
        "agent37sb" => {
            if a37_key != KEY {
                return answer(401, json!({ "error": "invalid_api_key" }));
            }
            match (method.as_str(), rest) {
                ("POST", ["instances", id, "exec"]) => {
                    if !home(id).exists() {
                        return answer(404, json!({ "error": "not_found" }));
                    }
                    // The host drops one call; made again, it carries the same name.
                    let name = body["name"].as_str().unwrap_or_default();
                    if name.is_empty() || first(world, format!("exec {id}")) {
                        return answer(502, json!({ "error": "container_unreachable" }));
                    }
                    let command = body["command"].as_str().unwrap_or_default().to_string();
                    let background = body["background"].as_bool().unwrap_or(false);
                    let (exit, stdout) = run(&home(id), "sh", &["-c".into(), command], "", &Value::Null, background).await;
                    match background {
                        true => answer(200, json!({ "pid": 4821 })),
                        false => answer(200, json!({ "exit_code": exit, "stdout": stdout, "stderr": "", "truncated": false })),
                    }
                }
                _ => answer(404, json!({ "error": "not_found" })),
            }
        }
        "e2b" => {
            if api_key != KEY {
                return answer(401, json!({ "code": 401, "message": "authorization header is missing" }));
            }
            let detail = |w: &mut World, id: &str| {
                state(w, id).map(|s| {
                    let s = if s == "stopped" { "paused" } else { "running" };
                    json!({ "sandboxID": id, "state": s, "domain": "e2b.test", "envdAccessToken": format!("tok-{id}") })
                })
            };
            match (method.as_str(), rest) {
                ("GET", ["v2", "sandboxes"]) => answer(200, json!([])),
                // Dray's own template, as if already built.
                ("GET", ["templates", _, "builds"]) => answer(200, json!([{ "buildID": "b1", "status": "ready" }])),
                ("POST", ["v2", "sandboxes"]) => {
                    if body["network"]["allowPublicTraffic"] != json!(true) || body["autoPause"] != json!(true) {
                        return answer(400, json!({ "code": 400, "message": "public and paused" }));
                    }
                    let mut w = world.lock().unwrap();
                    let from = body["templateID"].as_str().filter(|t| w.snapshots.contains_key(*t)).map(str::to_string);
                    let id = make(&mut w, "e2b", from.as_deref());
                    w.boxes.insert(id.clone(), ("running".into(), 0));
                    answer(201, json!({ "sandboxID": id, "templateID": "base", "envdAccessToken": format!("tok-{id}"), "domain": "e2b.test" }))
                }
                ("GET", ["sandboxes", id]) => match detail(&mut world.lock().unwrap(), id) {
                    Some(d) => answer(200, d),
                    None => answer(404, json!({ "code": 404, "message": "sandbox not found" })),
                },
                ("POST", ["sandboxes", id, "pause"]) => {
                    let mut w = world.lock().unwrap();
                    match state(&mut w, id).as_deref() {
                        Some("stopped") => answer(409, json!({ "code": 409, "message": "already paused" })),
                        Some(_) => {
                            set(&mut w, id, "stopped");
                            answer(204, json!({}))
                        }
                        None => answer(404, json!({ "code": 404, "message": "sandbox not found" })),
                    }
                }
                ("POST", ["v2", "sandboxes", id, "connect"]) => {
                    let mut w = world.lock().unwrap();
                    match set(&mut w, id, "running") {
                        true => answer(201, json!({ "sandboxID": id, "envdAccessToken": format!("tok-{id}") })),
                        false => answer(404, json!({ "code": 404, "message": "sandbox not found" })),
                    }
                }
                ("POST", ["sandboxes", _, "timeout"]) => answer(204, json!({})),
                ("DELETE", ["sandboxes", id]) => match remove(&mut world.lock().unwrap(), id) {
                    true => answer(204, json!({})),
                    false => answer(404, json!({ "code": 404, "message": "sandbox not found" })),
                },
                ("POST", ["sandboxes", id, "fork"]) => {
                    let mut w = world.lock().unwrap();
                    if state(&mut w, id).as_deref() == Some("stopped") {
                        return answer(409, json!({ "code": 409, "message": "paused" }));
                    }
                    match fork(&mut w, "e2b", id) {
                        Some(new) => {
                            w.boxes.insert(new.clone(), ("running".into(), 0));
                            answer(201, json!([{ "sandbox": { "sandboxID": new, "envdAccessToken": format!("tok-{new}") } }]))
                        }
                        None => answer(404, json!({ "code": 404, "message": "sandbox not found" })),
                    }
                }
                ("POST", ["sandboxes", id, "snapshots"]) => {
                    let name = body["name"].as_str().unwrap().to_string();
                    snapshot(&mut world.lock().unwrap(), id, &name);
                    answer(201, json!({ "snapshotID": format!("team/{name}:default"), "names": [format!("team/{name}")] }))
                }
                ("GET", ["snapshots"]) => {
                    let all: Vec<Value> =
                        world.lock().unwrap().snapshots.keys().map(|name| json!({ "snapshotID": format!("team/{name}:default") })).collect();
                    answer(200, Value::Array(all))
                }
                ("DELETE", ["templates", name]) => match world.lock().unwrap().snapshots.remove(*name) {
                    Some(_) => answer(204, json!({})),
                    None => answer(404, json!({ "code": 404, "message": "template not found" })),
                },
                _ => answer(404, json!({ "code": 404, "message": format!("no route {method} {path}") })),
            }
        }
        "envd" if path.ends_with("/process.Process/Start") => {
            if envd_token != format!("tok-{envd_box}") {
                return answer(401, json!({ "code": 401, "message": "unauthorized access" }));
            }
            let message: Value = bytes.get(5..).and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null);
            let process = &message["process"];
            let args: Vec<String> = process["args"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap().to_string()).collect();
            let (exit, stdout) = run(&home(&envd_box), process["cmd"].as_str().unwrap(), &args, "", &process["envs"], false).await;
            use base64::Engine;
            let frame = |flags: u8, v: Value| {
                let mut f = super::e2b::frame(&v);
                f[0] = flags;
                f
            };
            let mut out = frame(0, json!({ "event": { "start": { "pid": 1 } } }));
            out.extend(frame(0, json!({ "event": { "data": { "stdout": base64::engine::general_purpose::STANDARD.encode(stdout) } } })));
            let end = if exit == 0 { json!({ "exited": true }) } else { json!({ "exitCode": exit, "exited": true }) };
            out.extend(frame(0, json!({ "event": { "end": end } })));
            out.extend(frame(2, json!({})));
            raw(out)
        }
        _ => answer(404, json!({ "code": "not_found", "message": format!("no route {method} {path}") })),
    }
}
