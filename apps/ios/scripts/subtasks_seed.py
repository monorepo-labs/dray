"""Seeds a dray-serve home for checking subtasks on iOS (#2175): a bot whose
tasks have subtasks, one on its parent's branch (sharing the parent's PR) and
one on a branch of its own. The parent and the subtask beside it each carry a
need line, so only the parent belongs on Waiting on you. The parent's chat
holds a long prompt and a short one, for the three-line clamp.

    python3 scripts/subtasks_seed.py [home]
    DRAY_HOME=/private/tmp/dray-subtasks dray-serve --port 47112 &
    python3 scripts/subtasks_seed.py proxy 7461 47112   # needs `websockets`

The proxy answers `pr_marks` with the two PRs, since the project has no git,
and forwards everything else. Under /private/tmp: see waiting_seed.py.
"""
import asyncio, json, os, shutil, sys, uuid
from datetime import datetime, timedelta, timezone

PRS = [
    {"number": 1990, "headRefName": "export-page", "isDraft": True, "state": "OPEN", "checksState": "CLEAR",
     "url": "https://github.com/monorepo-labs/dray/pull/1990", "mergeable": "MERGEABLE", "mergeStateStatus": "DRAFT"},
    {"number": 1879, "headRefName": "export-timeout", "isDraft": False, "state": "OPEN", "checksState": "RUNNING",
     "url": "https://github.com/monorepo-labs/dray/pull/1879", "mergeable": "MERGEABLE", "mergeStateStatus": "BLOCKED"},
]


async def proxy(listen, up_port):
    import websockets

    async def handle(client):
        async with websockets.connect(f"ws://127.0.0.1:{up_port}{client.request.path}", max_size=None) as up:
            async def down():
                async for m in up:
                    await client.send(m)
            task = asyncio.create_task(down())
            try:
                async for m in client:
                    msg = json.loads(m) if m.startswith("{") else {}
                    if msg.get("cmd") == "pr_marks":
                        await client.send(json.dumps({"id": msg.get("id"), "ok": PRS}))
                    else:
                        await up.send(m)
            finally:
                task.cancel()

    async with websockets.serve(handle, "0.0.0.0", listen, max_size=None):
        print("proxy on", listen, "->", up_port, flush=True)
        await asyncio.Future()


if sys.argv[1:2] == ["proxy"]:
    asyncio.run(proxy(int(sys.argv[2]), int(sys.argv[3])))
    sys.exit()

ROOT = sys.argv[1] if len(sys.argv) > 1 else "/private/tmp/dray-subtasks"
now = datetime.now(timezone.utc)
stamp = lambda d: d.isoformat(timespec="milliseconds").replace("+00:00", "Z")


def write_log(sid, turns, start):
    with open(f"{ROOT}/sessions/{sid}.jsonl", "w") as f:
        seq = 0
        for i, (prompt, reply) in enumerate(turns):
            at = start + timedelta(minutes=i)
            for p in (
                {"type": "user_message", "text": prompt, "images": [], "issues": [], "baseline": None,
                 "queued": False, "from": None, "cwd": None},
                {"type": "assistant_text", "block": {"messageId": f"msg_{i}", "index": 0}, "text": reply},
                {"type": "turn_completed", "status": "success", "stopReason": "end_turn", "finalText": reply},
            ):
                f.write(json.dumps({"id": str(uuid.uuid4()), "sessionId": sid, "harness": "claude_code", "seq": seq,
                                    "ts": stamp(at), "turnId": None, "subagent": None, "payload": p},
                                   separators=(",", ":")) + "\n")
                seq += 1


def entry(sid, cwd, title, minutes_ago, branch="main", hidden=False, parent=None, need=None):
    modified = now - timedelta(minutes=minutes_ago)
    e = {"sessionId": sid, "harness": "claude_code", "cwd": cwd, "projectPath": cwd, "branch": branch,
         "worktreeName": None, "worktreeRemoved": False, "title": title, "titleLocked": True,
         "model": "haiku", "effort": "low", "permissionMode": "auto", "fast": False, "status": "idle",
         "forkFrom": None, "threadId": None, "issues": [], "parentSessionId": parent,
         "created": stamp(modified - timedelta(hours=1)), "modified": stamp(modified), "archived": False,
         "pinned": False, "hidden": hidden, "aside": False, "continueOff": False}
    if need:
        e["need"] = {"text": need, "at": stamp(now)}
    return e


shutil.rmtree(ROOT, ignore_errors=True)
proj = f"{ROOT}/proj"
os.makedirs(proj)
os.makedirs(f"{ROOT}/sessions")

bid = str(uuid.uuid4())
bot_path = f"{ROOT}/bots/{bid}"
os.makedirs(bot_path + "/memory")
open(bot_path + "/AGENTS.md", "w").write("# Developer\n")
bot = {"id": bid, "name": "Developer", "path": bot_path, "created": stamp(now - timedelta(days=30)),
       "avatar": {"shape": "cloud", "hue": 250.0}}

LONG = ("Build the export page for invoices. It needs a date range picker at the top, a format switch for CSV and PDF, "
        "and a preview of the first twenty rows before the download starts. Keep the layout in line with the reports "
        "page, reuse its table component, and make sure the empty state says what to change when a range holds no "
        "invoices. Open a draft PR when it builds and the tests pass.")
chat, page, tester, api, timeout, deps = (str(uuid.uuid4()) for _ in range(6))
write_log(chat, [(LONG, "Started a task on it."), ("And speed up the export API while you're there.", "On it.")],
          now - timedelta(hours=2))
write_log(page, [(LONG, "Built the page and opened draft #1990."), ("Looks good, ship the copy as is.", "Done.")],
          now - timedelta(hours=1))
for sid, title in ((tester, "Test the export page"), (api, "Speed up the export API"),
                   (timeout, "Fix the export API timeout"), (deps, "Bump deps")):
    write_log(sid, [(f"{title}.", "Working on it.")], now - timedelta(hours=1))

index = [
    entry(chat, bot_path, "Developer", 5),
    entry(page, proj, "Build the export page", 40, "export-page", True, chat, "Say whether the preview can ship as a draft."),
    # On its parent's branch: shares #1990, and its need line must not reach the card.
    entry(tester, proj, "Test the export page", 30, "export-page", True, page, "Waiting for the parent to push."),
    entry(api, proj, "Speed up the export API", 1, "export-api", True, chat),
    # On a branch of its own: keeps #1879.
    entry(timeout, proj, "Fix the export API timeout", 1, "export-timeout", True, api),
    entry(deps, proj, "Bump deps", 50, "main", True, chat, "Say whether to pin React 20."),
]
json.dump([bot], open(f"{ROOT}/bots.json", "w"))
json.dump(index, open(f"{ROOT}/sessions/index.json", "w"))
print(json.dumps({"chat": chat, "page": page, "tester": tester, "api": api, "timeout": timeout}))
