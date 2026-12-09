"""Seeds a dray-serve home and fakes Dray Cloud's control plane, for CloudSleepTests (#1978).

    python3 scripts/cloud_sleep_plane.py          # seeds, starts dray-serve, serves the plane on :47199
    node scripts/cloud_sleep_bot.mjs <bot id>     # the bot's chat, on Haiku at low effort
    curl -s localhost:47199/_stop                 # pauses the "machine" (stops dray-serve)
    curl -s localhost:47199/_start                # brings it back by hand

dray-serve is the worktree's debug build: `cargo build --no-default-features --features serve
--bin dray-serve` in apps/desktop/src-tauri. BOAT_ID and cloud.json make it a Cloud machine,
so its welcome names this plane's resume route.

POST /api/cloud/resume with the serve token as bearer and {"machine"} (or a bare {"sandbox"}) starts the server
after 3s, the way a real resume takes a moment; every call is logged to plane.log.
"""
import json, os, shutil, subprocess, threading, time, uuid
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = "/private/tmp/pr1978"
HOME = f"{ROOT}/home"
SERVE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../desktop/src-tauri/target/debug/dray-serve")
TOKEN = "1978" * 16
SANDBOX = "bx_pr1978test"
MACHINE = "row-pr1978test"
PLANE = 47199
PORT = 47198
now = datetime.now(timezone.utc)
stamp = lambda d: d.isoformat(timespec="milliseconds").replace("+00:00", "Z")
LOG = open("/tmp/cloud_sleep_plane.log", "a", buffering=1)


def log(*a):
    LOG.write(time.strftime("%H:%M:%S ") + " ".join(map(str, a)) + "\n")


def session(cwd, title, turns, hidden=False):
    sid = str(uuid.uuid4())
    at = now - timedelta(minutes=30)
    lines = []
    for i, (ask, reply) in enumerate(turns):
        lines += [
            {"type": "user_message", "text": ask, "images": [], "issues": [], "baseline": None,
             "queued": False, "from": None, "cwd": None},
            {"type": "assistant_text", "block": {"messageId": f"msg_{i}", "index": 0}, "text": reply},
            {"type": "turn_completed", "status": "success", "stopReason": "end_turn", "finalText": reply},
        ]
    with open(f"{HOME}/sessions/{sid}.jsonl", "w") as f:
        for seq, p in enumerate(lines):
            f.write(json.dumps({"id": str(uuid.uuid4()), "sessionId": sid, "harness": "claude_code", "seq": seq,
                                "ts": stamp(at + timedelta(seconds=seq)), "turnId": None, "subagent": None,
                                "payload": p}) + "\n")
    return {"sessionId": sid, "harness": "claude_code", "cwd": cwd, "projectPath": cwd, "branch": "main",
            "worktreeName": None, "worktreeRemoved": False, "title": title, "titleLocked": True,
            "model": "haiku", "effort": "low", "permissionMode": "auto", "fast": False, "status": "idle",
            "forkFrom": None, "threadId": None, "issues": [], "parentSessionId": None,
            "created": stamp(at), "modified": stamp(at + timedelta(seconds=len(lines))), "archived": False,
            "pinned": False, "hidden": hidden, "aside": False, "continueOff": False}


def seed():
    shutil.rmtree(ROOT, ignore_errors=True)
    os.makedirs(f"{HOME}/sessions")
    proj = f"{ROOT}/proj"
    os.makedirs(proj)
    subprocess.run(["git", "init", "-q", proj])
    bid = str(uuid.uuid4())
    path = f"{HOME}/bots/{bid}"
    os.makedirs(path + "/memory")
    open(path + "/AGENTS.md", "w").write("# Ops\nReply in one short sentence.\n")
    bot = {"id": bid, "name": "Ops", "path": path, "created": stamp(now - timedelta(days=2)),
           "avatar": {"shape": "cloud", "hue": 185.0}}
    plain = session(proj, "Fix login redirect", [("Fix the login redirect", "Fixed: it now returns to the page you came from.")])
    open(f"{HOME}/serve-token", "w").write(TOKEN)
    os.chmod(f"{HOME}/serve-token", 0o600)
    json.dump([bot], open(f"{HOME}/bots.json", "w"))
    json.dump([plain], open(f"{HOME}/sessions/index.json", "w"))
    json.dump({"url": f"http://127.0.0.1:{PLANE}/api/cloud/", "secret": "s", "kind": "bot", "machine": MACHINE},
              open(f"{HOME}/cloud.json", "w"))
    log("seeded bot", bid, "plain", plain["sessionId"])


proc = None
lock = threading.Lock()


def start():
    global proc
    with lock:
        if proc and proc.poll() is None:
            return "already up"
        env = dict(os.environ, DRAY_HOME=HOME, BOAT_ID=SANDBOX, DRAY_NO_ANALYTICS="1")
        env.pop("DRAY_SESSION_ID", None)
        proc = subprocess.Popen([SERVE, "--port", str(PORT)], env=env,
                                stdout=open(f"{ROOT}/serve.log", "a"), stderr=subprocess.STDOUT)
        log("server started pid", proc.pid)
        return "started"


def stop():
    global proc
    with lock:
        if not proc or proc.poll() is not None:
            return "already down"
        proc.terminate()
        proc.wait(10)
        log("server stopped")
        return "stopped"


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, body=None):
        data = json.dumps(body).encode() if body is not None else b""
        self.send_response(code)
        if body is not None:
            self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/_start":
            return self.reply(200, start())
        if self.path == "/_stop":
            return self.reply(200, stop())
        self.reply(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/api/cloud/resume":
            auth = self.headers.get("Authorization", "")
            try:
                named = json.loads(body or b"{}")
            except ValueError:
                named = {}
            # The site's rule: the Cloud row's id where named, else the provider's.
            machine = named.get("machine")
            ok = auth == f"Bearer {TOKEN}" and (machine == MACHINE if machine else named.get("sandbox") == SANDBOX)
            log("RESUME", "ok" if ok else "refused", machine or named.get("sandbox"), "token-match" if auth == f"Bearer {TOKEN}" else "token-mismatch")
            if not ok:
                return self.reply(404, {"error": "gone"})
            threading.Timer(3, start).start()
            return self.reply(200, {"state": "starting"})
        self.reply(204)


if __name__ == "__main__":
    seed()
    start()
    ThreadingHTTPServer(("127.0.0.1", PLANE), H).serve_forever()
