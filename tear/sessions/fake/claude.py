#!/usr/bin/env python3
"""Stands in for the `claude` CLI on a dray-serve's PATH, for tear's session models.

It speaks just enough stream-json for the server's real parse -> map -> ingest
path, and the test decides when anything happens: every step of a turn
(tool call start, tool result, the closing `result`, the child exiting) is a
line written to this child's control FIFO, `$FAKE_CLAUDE_DIR/<sid>/ctl`.

Everything the child is given on stdin is appended to `<sid>/stdin.jsonl`, and
every child writes `<sid>/children.jsonl` lines for spawn and exit, so the test
reads what actually reached the agent rather than what the server says it sent.
`<sid>/state.json` says whether a turn is open, for the test's `choices`.
"""

import json
import os
import select
import sys
import time
import uuid

ROOT = os.environ.get("FAKE_CLAUDE_DIR", "/tmp/fake-claude")

# The wrapper marked this pid as starting; python is up, so it no longer is.
try:
    os.remove(os.path.join(ROOT, "starting", str(os.getpid())))
except OSError:
    pass


def args():
    sid, prev = None, None
    for a in sys.argv[1:]:
        if prev in ("--session-id", "--resume"):
            sid = a
        prev = a
    return sid


if "--input-format" not in sys.argv:
    # The title probe, `--help` for flag sniffing, `--version`: one line.
    if "--version" in sys.argv:
        print("2.1.999 (Claude Code)")
    elif "--help" in sys.argv:
        print("Usage: claude [options]")
    else:
        print("Fake title")
    sys.exit(0)

SID = args() or "unknown"


def worktree():
    """`-w <name>`, as the CLI does it: a tree under the project on `worktree-<name>`, moved into."""
    if "-w" not in sys.argv:
        return
    name = sys.argv[sys.argv.index("-w") + 1]
    tree = os.path.join(os.getcwd(), ".claude", "worktrees", name)
    if not os.path.isdir(tree):
        import subprocess
        subprocess.run(["git", "worktree", "add", "-q", "-b", f"worktree-{name}", tree, "HEAD"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if os.path.isdir(tree):
        os.chdir(tree)


worktree()
DIR = os.path.join(ROOT, SID)
os.makedirs(DIR, exist_ok=True)
CTL = os.path.join(DIR, "ctl")
try:
    os.mkfifo(CTL)
except FileExistsError:
    pass


def append(name, obj):
    with open(os.path.join(DIR, name), "a") as f:
        f.write(json.dumps(obj) + "\n")


def out(obj):
    obj.setdefault("session_id", SID)
    obj.setdefault("uuid", str(uuid.uuid4()))
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


CWD = os.getcwd()
append("children.jsonl", {"ev": "spawn", "pid": os.getpid(), "resume": "--resume" in sys.argv, "cwd": CWD})

turn_open = False
tools = []  # open tool_use ids
held = 0  # user messages that arrived mid-turn, folded into it as the CLI does
turns = 0


def save_state():
    tmp = os.path.join(DIR, f"state.{os.getpid()}.tmp")
    with open(tmp, "w") as f:
        json.dump({"pid": os.getpid(), "cwd": CWD, "turnOpen": turn_open, "tools": tools, "turns": turns}, f)
    os.replace(tmp, os.path.join(DIR, "state.json"))


def init():
    out({"type": "system", "subtype": "init", "cwd": os.getcwd(), "tools": ["Bash"], "mcp_servers": [],
         "model": "claude-sonnet-4-5", "permissionMode": "default", "slash_commands": [], "apiKeySource": "none",
         "claude_code_version": "2.1.999", "output_style": "default", "agents": [], "skills": [], "plugins": [], "fast_mode_state": "off"})


def result(subtype="success", text="done"):
    usage = {"input_tokens": 1, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "output_tokens": 1}
    out({"type": "result", "subtype": subtype, "is_error": subtype != "success", "duration_ms": 1,
         "duration_api_ms": 1, "num_turns": 1, "result": text, "stop_reason": "end_turn",
         "total_cost_usd": 0, "usage": usage, "modelUsage": {}, "permission_denials": []})


def open_turn():
    global turn_open, turns
    turn_open = True
    turns += 1
    init()


def close_turn(subtype="success"):
    global turn_open, held
    for t in list(tools):
        tool_end(t)
    msg_id = "msg_" + uuid.uuid4().hex[:12]
    out({"type": "assistant", "message": {"model": "claude-sonnet-4-5", "id": msg_id, "type": "message",
         "role": "assistant", "content": [{"type": "text", "text": f"reply {turns}"}],
         "stop_reason": None, "usage": {"input_tokens": 1, "output_tokens": 1}}, "parent_tool_use_id": None})
    result(subtype)
    turn_open = False
    held = 0


def tool_start():
    tid = "toolu_" + uuid.uuid4().hex[:12]
    tools.append(tid)
    out({"type": "assistant", "message": {"model": "claude-sonnet-4-5", "id": "msg_" + uuid.uuid4().hex[:12],
         "type": "message", "role": "assistant",
         "content": [{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": "true"}}],
         "stop_reason": None, "usage": {"input_tokens": 1, "output_tokens": 1}}, "parent_tool_use_id": None})


def tool_end(tid=None):
    if not tools:
        return
    tid = tid or tools[0]
    tools.remove(tid)
    out({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "content": "ok", "is_error": False, "tool_use_id": tid}]},
        "parent_tool_use_id": None})


def on_stdin(line):
    global held
    append("stdin.jsonl", {"line": line})
    try:
        msg = json.loads(line)
    except ValueError:
        return
    kind = msg.get("type")
    if kind == "control_request":
        req = msg.get("request", {})
        out({"type": "control_response", "response": {"subtype": "success", "request_id": msg.get("request_id"),
             "response": {}}})
        if req.get("subtype") == "interrupt" and turn_open:
            close_turn("error_during_execution")
    elif kind == "user":
        if turn_open:
            held += 1
        else:
            open_turn()


def on_ctl(cmd):
    append("ctl.jsonl", {"cmd": cmd})
    if cmd == "tool_start" and turn_open:
        tool_start()
    elif cmd == "tool_end":
        tool_end()
    elif cmd == "result" and turn_open:
        close_turn()
    elif cmd.startswith("limit ") and turn_open:
        # The turn dies on the usage limit: a rejected rate-limit line, then its end.
        out({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": int(cmd.split()[1]),
             "rateLimitType": "five_hour", "isUsingOverage": False}})
        close_turn()
    elif cmd == "exit":
        append("children.jsonl", {"ev": "exit", "pid": os.getpid(), "turnOpen": turn_open})
        save_state_exit()
        os._exit(0)


def save_state_exit():
    global turn_open, tools
    turn_open = False
    tools = []
    save_state()


save_state()
ctl = os.open(CTL, os.O_RDWR | os.O_NONBLOCK)
stdin = sys.stdin.fileno()
bufs = {stdin: b"", ctl: b""}
while True:
    ready, _, _ = select.select([stdin, ctl], [], [])
    for fd in ready:
        chunk = os.read(fd, 65536)
        if fd == stdin and not chunk:
            append("children.jsonl", {"ev": "eof", "pid": os.getpid(), "turnOpen": turn_open})
            save_state_exit()
            sys.exit(0)
        bufs[fd] += chunk
        while b"\n" in bufs[fd]:
            raw, bufs[fd] = bufs[fd].split(b"\n", 1)
            line = raw.decode().strip()
            if not line:
                continue
            (on_stdin if fd == stdin else on_ctl)(line)
            save_state()
