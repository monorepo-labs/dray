// Settling and merging a task: a worktree session, its PR merged from the
// merge card (merge_pr with settle), settled and unsettled from the sidebar,
// against sends and turns ending. Real dray-serve; fake `claude` and `gh`.
//
//   bunx tear test sessions/settle.tear.ts --runs 60
import { existsSync, writeFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { assert, choice, host, test, type Choice } from "@anomaly/tear/mbt";
import { Serve, sendArgs } from "./lib/serve.ts";

type Act =
  | { op: "send"; text?: string; delayMs?: number }
  | { op: "result" }
  | { op: "toolStart" }
  | { op: "settle" }
  | { op: "unsettle" }
  | { op: "merge" };

type Reply = { ok?: unknown; err?: string; queued?: string | null } | null;

interface App {
  s: Serve;
  sid: string;
  tree: string;
  bug?: string;
}

/** `--plant-bug`: a settle that leaves the agent running, by resuming it right after. App code is not touched. */
const BUG = "settle-leaves-agent";

interface State {
  n: number;
  accepted: string[];
  /** Every op of each step's round, to tell a merge nothing raced. */
  ops: Record<number, string[]>;
  /** The step whose round was a lone merge on an idle task, answered ok. */
  loneMerge: number;
  idleAt: Record<number, boolean>;
}

const PR = 1;

function prFile(s: Serve) {
  return join(s.fakeDir, "gh", `pr-${PR}.json`);
}

const tasks = host<App, Act, Reply, unknown>({
  async open(ctx) {
    const s = new Serve();
    await s.start();
    await s.call("add_project", { path: s.project });
    const sid = crypto.randomUUID();
    const args = { ...sendArgs(sid, s.project, "P0", true), useWorktree: true, worktreeName: "task" };
    await s.call("send_msg", args);
    await s.settle();
    const tree = join(s.project, ".claude", "worktrees", "task");
    require("node:fs").mkdirSync(join(s.fakeDir, "gh"), { recursive: true });
    writeFileSync(prFile(s), JSON.stringify({ headRefName: "worktree-task", state: "OPEN" }));
    return { s, sid, tree, bug: ctx.bug };
  },
  async act(app, a) {
    const { s, sid } = app;
    const item = () => s.index().find((i) => i.sessionId === sid);
    try {
      switch (a.op) {
        case "send": {
          // A send a little after its round starts, to land inside the gap
          // between a merge's settle checking for a turn and stopping the agent.
          if (a.delayMs) await new Promise((r) => setTimeout(r, a.delayMs));
          const out = await s.call("send_msg", sendArgs(sid, item()?.cwd ?? app.tree, a.text!, false));
          return { queued: out?.queued?.text ?? null };
        }
        case "result":
          s.ctl(sid, "result");
          return null;
        case "toolStart":
          s.ctl(sid, "tool_start");
          return null;
        case "settle": {
          const ok = !!(await s.call("set_session_flags", { sessionId: sid, archived: true }));
          if (app.bug === BUG) await s.call("send_msg", sendArgs(sid, item()?.cwd ?? app.tree, "planted", false));
          return { ok };
        }
        case "unsettle":
          return { ok: !!(await s.call("set_session_flags", { sessionId: sid, archived: false })) };
        case "merge":
          return {
            ok: await s.call("merge_pr", { cwd: item()?.cwd ?? app.tree, number: PR, method: "squash", settle: sid }),
          };
      }
    } catch (e: any) {
      return { err: String(e.message).slice(0, 200) };
    }
  },
  settle: (app) => app.s.settle(200),
  observe(app) {
    const { s, sid } = app;
    const item = s.index().find((i) => i.sessionId === sid);
    const fake = s.fakeState(sid);
    const alive = s.childAlive(sid);
    const queue = s.events("queue_changed").filter((q) => q.sessionId === sid).at(-1)?.queued ?? [];
    const status = s.events("session_status").filter((q) => q.sessionId === sid).at(-1)?.status ?? null;
    let pr = "OPEN";
    try {
      pr = JSON.parse(readFileSync(prFile(s), "utf8")).state;
    } catch {}
    const logged = s
      .sessionLog(sid)
      .filter((e) => e.payload?.type === "user_message")
      .map((e) => e.payload.text);
    return {
      archived: !!item?.archived,
      worktreeRemoved: !!item?.worktreeRemoved,
      treeOnDisk: existsSync(app.tree),
      agentInTree: alive && !!fake?.cwd?.includes("/.claude/worktrees/"),
      cwdInTree: !!item?.cwd?.includes("/.claude/worktrees/"),
      alive,
      turnOpen: alive && !!fake?.turnOpen,
      // Gone while its last word was "turn open": nothing in this model
      // crashes a child, so only a stop can have ended it mid-turn.
      killedMidTurn: !alive && !!fake?.turnOpen,
      status,
      queue: queue.map((q: any) => q.text),
      pr,
      logged,
    };
  },
  close: (app) => app.s.close(),
});

const tokens = (texts: string[]) => texts.flatMap((t) => t.match(/\bP\d+\b/g) ?? []);

export default test<Act, State, { tasks: typeof tasks }>({
  id: "settle-merge",
  bug: BUG,
  description: "Settle, unsettle and merge-and-settle racing sends and turn ends",
  maxSteps: 10,
  concurrency: 2,
  hosts: { tasks },
  state: () => ({ n: 1, accepted: [], ops: {}, loneMerge: -1, idleAt: {} }),
  choices(w): Choice<Act>[] {
    const snap = w.snapshots.tasks as any;
    if (!snap) return [];
    const out: Choice<Act>[] = [];
    // The composer is there while the row is live; the sidebar refuses a
    // settle mid-turn, so it is only offered at rest, as the app offers it.
    if (!snap.archived) {
      out.push(choice<Act>({ op: "send" }, 2));
      for (const delayMs of [40, 70, 100, 140]) out.push(choice<Act>({ op: "send", delayMs }, 1));
    }
    if (snap.turnOpen) {
      out.push(choice<Act>({ op: "result" }, 3));
      out.push(choice<Act>({ op: "toolStart" }, 1));
    }
    if (!snap.archived && snap.status !== "in_progress") out.push(choice<Act>({ op: "settle" }, 1));
    if (snap.archived) out.push(choice<Act>({ op: "unsettle" }, 1));
    if (snap.pr === "OPEN" && !snap.archived) out.push(choice<Act>({ op: "merge" }, 2));
    return out;
  },
  act(w, a) {
    const snap = w.snapshots.tasks as any;
    if (a.op === "send") a = { ...a, text: `P${w.state.n++}` };
    (w.state.ops[w.step] ??= []).push(a.op);
    w.state.idleAt[w.step] = !snap.turnOpen && snap.status !== "in_progress";
    w.hosts.tasks.send(a);
  },
  reply(w, sent, reply) {
    const a = sent.action as Act;
    const r = reply as Reply;
    if (a.op === "send" && r && !r.err) w.state.accepted.push(a.text!);
    // A merge alone in its round, on an idle task, is the case the settle
    // must always follow: nothing could have started a turn under it.
    const ops = w.state.ops[sent.step] ?? [];
    if (a.op === "merge" && r?.ok === true && ops.length === 1 && w.state.idleAt[sent.step]) {
      w.state.loneMerge = sent.step;
    }
  },
  check(w) {
    const snap = w.snapshots.tasks as any;
    if (!snap) return;
    assert(!(snap.archived && snap.alive), "settled-means-stopped",
      `the session is settled but its agent is still running (turn open: ${snap.turnOpen})`);
    assert(!snap.killedMidTurn, "no-turn-killed",
      `the agent was stopped mid-turn (settled: ${snap.archived}); last prompts ${tokens(snap.logged).slice(-2).join(",")}`);
    assert(!(snap.archived && snap.queue.length), "settled-holds-no-queue",
      `the session is settled but still shows queued prompts ${snap.queue.join(",")}`);
    if (snap.treeOnDisk === false) {
      // Unsettling after a merge keeps the tree gone; the row must say so.
      assert(snap.worktreeRemoved, "removed-tree-recorded", "the worktree is gone but the index still claims it");
      assert(!snap.cwdInTree, "cwd-left-removed-tree", "the worktree is gone but the session's cwd still points into it");
      assert(!snap.agentInTree, "no-agent-in-removed-tree", "an agent is running in a deleted worktree");
    }
    if (w.state.loneMerge === w.step) {
      assert(snap.archived, "merge-settles-idle-task", "merged an idle task's PR with settle, and the task is not settled");
      assert(!snap.treeOnDisk, "merge-deletes-tree", "merged an idle task's PR with settle, and its worktree is still there");
    }
    const logged = tokens(snap.logged);
    const atRest = !snap.alive || !snap.turnOpen;
    if (atRest) {
      const lost = w.state.accepted.filter((t) => !logged.includes(t));
      assert(lost.length === 0, "accepted-prompt-not-lost",
        `prompts the server accepted never reached the log: ${lost.join(",")} (queue shows ${snap.queue.join(",") || "nothing"})`);
    }
  },
});
