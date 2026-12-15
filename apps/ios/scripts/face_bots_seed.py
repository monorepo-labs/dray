"""Adds bots in every shape and several colours (new names, old hues, retired
shapes) to a home `pnpm seed bot` wrote, for BotFaceShotsTests (#2034). Prints
the chat ids to mark working once the server is up, since its start resets them."""
import json, os, sys, uuid
from datetime import datetime, timedelta, timezone

H = sys.argv[1]
now = datetime.now(timezone.utc)
stamp = lambda d: d.isoformat(timespec="milliseconds").replace("+00:00", "Z")

BOTS = [
    ("Worker", {"shape": "round", "hue": 250, "colour": "blue"}, "in_progress"),
    ("Reader", {"shape": "cloud", "hue": 295, "colour": "purple"}, "completed"),
    ("Default", {"shape": "round", "hue": 250, "colour": "white"}, "idle"),
    ("Old Organic", {"shape": "organic", "hue": 25}, "idle"),
    ("Old Sun", {"shape": "sun", "hue": 145}, "idle"),
    ("Boxy Amber", {"shape": "boxy", "hue": 80, "colour": "amber"}, "idle"),
    ("Capsule Brown", {"shape": "capsule", "hue": 50, "colour": "brown"}, "idle"),
    ("Hexagon Grey", {"shape": "hexagon", "hue": 250, "colour": "grey"}, "idle"),
    ("Triangle Yellow", {"shape": "triangle", "hue": 80, "colour": "yellow"}, "idle"),
    ("Clover Teal", {"shape": "clover", "hue": 185, "colour": "teal"}, "idle"),
    ("Ghost Pink", {"shape": "ghost", "hue": 340, "colour": "pink"}, "idle"),
    ("Brain Orange", {"shape": "brain", "hue": 50, "colour": "orange"}, "idle"),
]

bots = json.load(open(f"{H}/bots.json"))
index = json.load(open(f"{H}/sessions/index.json"))
bots = [b for b in bots if not b["id"].startswith("face")]
index = [i for i in index if not i["sessionId"].startswith("face")]
working = []
for n, (name, avatar, status) in enumerate(BOTS):
    bid = f"face{n:04d}-0000-4000-8000-000000000000"
    path = f"{H}/bots/{bid}"
    os.makedirs(path + "/memory", exist_ok=True)
    open(path + "/AGENTS.md", "w").write(f"# {name}\n")
    bots.append({"id": bid, "name": name, "path": path, "created": stamp(now - timedelta(days=2)), "avatar": avatar})
    sid = f"face{n:04d}-1111-4000-8000-000000000000"
    at = now - timedelta(minutes=5 + n)
    reply = f"{name} here."
    lines = [
        {"type": "user_message", "text": "Hi", "images": [], "issues": [], "baseline": None, "queued": False, "from": None, "cwd": None},
        {"type": "assistant_text", "block": {"messageId": "msg_1", "index": 0}, "text": reply},
        {"type": "turn_completed", "status": "success", "stopReason": "end_turn", "finalText": reply},
    ]
    with open(f"{H}/sessions/{sid}.jsonl", "w") as f:
        for seq, p in enumerate(lines):
            f.write(json.dumps({"id": f"{sid[:8]}-{seq}", "sessionId": sid, "harness": "claude_code", "seq": seq,
                                "ts": stamp(at + timedelta(seconds=seq)), "turnId": None, "subagent": None, "payload": p}) + "\n")
    index.append({"sessionId": sid, "harness": "claude_code", "cwd": path, "projectPath": path, "branch": None,
                  "worktreeName": None, "worktreeRemoved": False, "title": name, "titleLocked": True,
                  "model": "haiku", "effort": "low", "permissionMode": "auto", "fast": False,
                  "status": "completed" if status == "completed" else "idle",
                  "forkFrom": None, "threadId": None, "issues": [], "parentSessionId": None,
                  "created": stamp(at), "modified": stamp(at + timedelta(seconds=3)), "archived": False,
                  "pinned": False, "hidden": False, "aside": False, "continueOff": False})
    if status == "in_progress":
        working.append(sid)
json.dump(bots, open(f"{H}/bots.json", "w"))
json.dump(index, open(f"{H}/sessions/index.json", "w"))
print(" ".join(working))
