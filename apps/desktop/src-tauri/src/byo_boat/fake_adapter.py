#!/usr/bin/env python3
# A sandbox adapter for Dray's tests (#2247): every box is a folder under
# ./state, its home inside, so a file one command writes the next reads.
# Speaks the protocol in docs/sandbox-adapters.md, and answers the optional
# commands only where adapter.json declares them, as a real one would.
import json, os, shutil, subprocess, sys, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
STATE = os.path.join(HERE, "state")
KEY = "fake-key"
DECLARED = json.load(open(os.path.join(HERE, "adapter.json"))).get("commands", [])


def answer(value):
    print(json.dumps({"ok": value}))
    sys.exit(0)


def refuse(code, message):
    print(json.dumps({"error": {"code": code, "message": message}}))
    sys.exit(0)


def box(i):
    d = os.path.join(STATE, "boxes", i)
    if not os.path.isdir(d):
        refuse("not_found", "no box " + i)
    return d


def state(d, to=None):
    p = os.path.join(d, "state")
    if to:
        open(p, "w").write(to)
    return open(p).read()


req = json.loads(sys.stdin.readline())
print("a log line Dray must skip")
if req.get("protocol") != 1:
    refuse("protocol", "protocol 1 only")
if req["key"] != KEY:
    refuse("bad_key", "that key is wrong: " + req["key"])
cmd, a = req["command"], req["args"]
optional = {"sizes", "write_file", "port", "fork", "snapshot_save", "snapshot_get", "snapshot_delete", "resize", "keep_awake"}
named = "snapshot" if cmd.startswith("snapshot_") else cmd
if cmd in optional and named not in DECLARED:
    refuse("unsupported", cmd + " isn't declared")
os.makedirs(os.path.join(STATE, "boxes"), exist_ok=True)
os.makedirs(os.path.join(STATE, "snaps"), exist_ok=True)

if cmd == "whoami":
    answer({"login": "fake@dray.test", "org": "fake-org"})
elif cmd == "sizes":
    answer(["small", "big"])
elif cmd == "create":
    i = "box-" + uuid.uuid4().hex[:10]
    d = os.path.join(STATE, "boxes", i)
    src = a["from"]
    if "snapshot" in src:
        s = os.path.join(STATE, "snaps", src["snapshot"])
        if not os.path.isdir(s):
            refuse("not_found", "no snapshot " + src["snapshot"])
        shutil.copytree(s, os.path.join(d, "home"))
    else:
        os.makedirs(os.path.join(d, "home"))
    state(d, "running")
    open(os.path.join(d, "size"), "w").write(a["size"])
    answer({"id": i})
elif cmd == "get":
    answer({"id": a["id"], "state": state(box(a["id"]))})
elif cmd in ("stop", "resume"):
    state(box(a["id"]), "stopped" if cmd == "stop" else "running")
    answer({})
elif cmd == "resize":
    open(os.path.join(box(a["id"]), "size"), "w").write(a["size"])
    answer({})
elif cmd == "delete":
    shutil.rmtree(box(a["id"]))
    answer({})
elif cmd == "exec":
    d = box(a["id"])
    if state(d) != "running":
        refuse("conflict", "box isn't running")
    env = dict(os.environ, HOME=os.path.join(d, "home"))
    env.update({k: v if isinstance(v, str) else json.dumps(v) for k, v in (a.get("env") or {}).items()})
    run = subprocess.run(["bash", "-c", a["script"]], cwd=env["HOME"], env=env, capture_output=True, text=True, timeout=a["timeout"])
    answer({"exit": run.returncode, "stdout": run.stdout})
elif cmd == "write_file":
    p = os.path.join(box(a["id"]), "home", a["path"])
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, "w").write(a["text"])
    os.chmod(p, 0o600)
    answer({})
elif cmd == "port":
    answer({"url": "https://%s-%d.fake.test" % (a["id"], a["port"])})
elif cmd == "fork":
    i = "box-" + uuid.uuid4().hex[:10]
    d = os.path.join(STATE, "boxes", i)
    shutil.copytree(os.path.join(box(a["id"]), "home"), os.path.join(d, "home"))
    state(d, "running")
    answer({"id": i})
elif cmd == "snapshot_save":
    s = os.path.join(STATE, "snaps", a["name"])
    shutil.rmtree(s, ignore_errors=True)
    shutil.copytree(os.path.join(box(a["id"]), "home"), s)
    answer({})
elif cmd == "snapshot_get":
    answer({"state": "ready" if os.path.isdir(os.path.join(STATE, "snaps", a["name"])) else "missing"})
elif cmd == "snapshot_delete":
    s = os.path.join(STATE, "snaps", a["name"])
    if not os.path.isdir(s):
        refuse("not_found", "no snapshot " + a["name"])
    shutil.rmtree(s)
    answer({})
elif cmd == "keep_awake":
    answer({})
else:
    refuse("unknown_command", "no command " + cmd)
