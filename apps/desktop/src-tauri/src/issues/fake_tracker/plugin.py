#!/usr/bin/env python3
# An issue tracker plugin for Dray's tests (#1885): 3,000 issues made up from
# their numbers, what is written kept in ./state.json. The `mode` field picks
# how it goes wrong, so one program is every bad plugin the tests need.
import json, os, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
STATE = os.path.join(HERE, "state.json")
TOKEN = "fake-token"
COUNT = 3000
STATES = [
    {"id": "s-todo", "name": "Todo", "kind": "unstarted", "color": "#e2e2e2"},
    {"id": "s-doing", "name": "Doing", "kind": "started", "color": "#f2c94c"},
    {"id": "s-done", "name": "Done", "kind": "completed", "color": "#5e6ad2"},
]
PROJECTS = [{"id": "p-web", "key": "WEB", "name": "Website", "states": STATES}, {"id": "p-api", "key": "API", "name": "Backend", "states": STATES}]
PRIORITIES = ["urgent", "high", "medium", "low", "none"]
WORDS = ["login", "export", "search", "billing", "upload", "sidebar"]


def answer(value):
    print(json.dumps({"ok": value}))
    sys.exit(0)


def refuse(code, message, **more):
    print(json.dumps({"error": {"code": code, "message": message, **more}}))
    sys.exit(0)


req = json.loads(sys.stdin.readline())
cmd, auth, a = req["command"], req["auth"], req["args"]
mode = auth.get("mode", "good")
with open(os.path.join(HERE, "calls"), "a") as f:
    f.write(cmd + "\n")

if mode == "slow":
    # A child of its own too, which has to go with it.
    subprocess.Popen(["sleep", "300"])
    time.sleep(300)
if mode == "crash":
    raise RuntimeError("it fell over holding " + auth["token"])
if mode == "notjson":
    print("<html>Bad gateway</html>")
    sys.exit(0)
if mode == "endless":
    while True:
        sys.stdout.write("x" * 65536)
if mode == "dropped" and cmd != "whoami":
    refuse("bad_key", "The token " + auth["token"] + " was revoked.")
if mode == "limited" and cmd != "whoami":
    refuse("rate_limited", "Slow down.", retryAfter=40)
if mode == "drops" and cmd in ("create", "comment"):
    raise ConnectionResetError("Connection reset by peer")
if mode == "unreached" and cmd == "filters":
    refuse("unreachable", "It couldn't be reached.")
if auth["token"] != TOKEN:
    refuse("bad_key", "That token isn't one. A token reads fake-token.")

made = json.load(open(STATE)) if os.path.exists(STATE) else {"new": [], "edits": {}, "comments": {}}


def row(n):
    kind = n % 6
    base = {
        "id": "id-%d" % n,
        "key": ("WEB-%d" if n % 2 else "API-%d") % n,
        "title": "Fix the %s, case %d" % (WORDS[n % len(WORDS)], n),
        "url": "https://example.com/i/%d" % n,
        "state": STATES[2] if kind == 5 else STATES[kind % 2],
        "priority": PRIORITIES[n % 5],
        "assignees": [{"name": "Ada"}] if n % 3 == 0 else [],
        "author": {"name": "Grace"},
        "labels": [{"name": "bug", "color": "#eb5757"}] if n % 4 == 0 else [],
        "project": {k: PROJECTS[0 if n % 2 else 1][k] for k in ("id", "key", "name")},
        "created": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(1760000000 + n * 600)),
        "updated": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(1760000000 + n * 600)),
    }
    return base


def rows():
    every = [row(n) for n in range(COUNT, 0, -1)]
    every = list(reversed(made["new"])) + every
    for r in every:
        r.update(made["edits"].get(r["id"], {}))
    return every


def save():
    json.dump(made, open(STATE, "w"))


def find():
    for r in rows():
        if r["id"] == a.get("id") or r["key"].lower() == a["key"].lower():
            return r
    refuse("not_found", "No issue " + a["key"] + ".")


if cmd == "whoami":
    answer({"login": "ada@example.com", "org": "Fake Org"})
elif cmd == "filters":
    if a.get("project"):
        # That project alone, and a label only it has.
        own = [p for p in PROJECTS if p["id"] == a["project"]]
        answer({"projects": own, "labels": [{"name": "bug", "color": "#eb5757"}, {"name": "only " + own[0]["key"]}], "types": []})
    answer({"projects": PROJECTS, "labels": [{"name": "bug", "color": "#eb5757"}], "types": []})
elif cmd in ("list", "search"):
    if mode == "noall" and a["scope"] == "all":
        refuse("invalid", "There is no list of everything here.")
    if mode == "badrows":
        good = row(3)
        answer({"issues": [{"id": 1}, "nope", {**good, "id": "x", "state": "Todo"}, good, {**row(9), "url": "javascript:alert(1)", "priority": "P0", "labels": "bug", "created": "yesterday"}]})
    if mode == "wrongshape":
        answer({"items": [row(3)]})
    if mode == "loop":
        answer({"issues": [row(3)], "next": "same"})
    found = [r for r in rows() if (r["state"]["kind"] == "completed") == (a["state"] == "closed")]
    if a["scope"] == "assigned":
        found = [r for r in found if r["assignees"]]
    if a.get("project"):
        found = [r for r in found if r["project"]["id"] == a["project"]]
    if a.get("label"):
        found = [r for r in found if any(l["name"] == a["label"] for l in r["labels"])]
    if a.get("text"):
        found = [r for r in found if a["text"].lower() in (r["title"] + r["key"]).lower()]
    start = int(a.get("cursor", 0))
    end = start + min(a["limit"], 40)
    answer({"issues": found[start:end], **({"next": str(end)} if end < len(found) else {})})
elif cmd == "get":
    r = find()
    answer({
        **r,
        "description": r.get("body") or "What **%s** should do." % r["title"],
        "comments": [{"author": {"name": "Grace"}, "body": "<p>Seen on <b>Safari</b> too.</p>", "format": "html", "created": r["created"]}] + made["comments"].get(r["id"], []),
        "states": STATES,
    })
elif cmd == "create":
    n = COUNT + 1 + len(made["new"])
    r = {**row(n), "title": a["title"], "body": a.get("body"), "state": STATES[0], "assignees": [{"name": "Ada"}], "priority": a.get("priority", "none")}
    p = next((p for p in PROJECTS if p["id"] == a.get("project")), None) or refuse("invalid", "Name a project.")
    r["project"] = {k: p[k] for k in ("id", "key", "name")}
    r["key"] = "%s-%d" % (p["key"], n)
    r["created"] = r["updated"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    made["new"].append(r)
    save()
    answer(r)
elif cmd == "comment":
    r = find()
    made["comments"].setdefault(r["id"], []).append({"author": {"name": "Ada"}, "body": a["body"], "created": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())})
    save()
    answer({})
elif cmd == "update":
    r = find()
    edit = made["edits"].setdefault(r["id"], {})
    if a.get("state"):
        edit["state"] = next(s for s in STATES if s["id"] == a["state"])
    if a.get("priority"):
        edit["priority"] = a["priority"]
    save()
    answer({})
else:
    refuse("unsupported", "No command " + cmd + ".")
