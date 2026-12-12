// The message queue: prompts sent while a turn runs, taken back with cancel,
// flushed at a tool result or the turn's end, stranded when the child dies.
// Drives a real dray-serve over its wire, a fake `claude` playing the agent.
//
//   bunx tear test sessions/queue.tear.ts --runs 100
import { assert, choice, expect, host, test, type Choice } from "@anomaly/tear/mbt";
import { Serve, sendArgs } from "./lib/serve.ts";

type Act =
  | { op: "send"; text?: string }
  | { op: "cancel" }
  | { op: "toolStart" }
  | { op: "toolEnd" }
  | { op: "result" }
  | { op: "crash" }
  | { op: "stop" };

type Reply = { queued?: string | null; cancelled?: string | null; err?: string } | null;

interface App {
  s: Serve;
  sid: string;
  bug?: string;
}

/** `--plant-bug`: a cancel whose prompt still goes out, as if the queue kept it. App code is not touched. */
const BUG = "cancel-keeps-prompt";

interface State {
  n: number;
  /** Prompts the server took, with the step that sent each. */
  accepted: string[];
  stepOf: Record<string, number>;
  /** Prompts a cancel handed back. */
  cancelled: string[];
}

const sessions = host<App, Act, Reply, unknown>({
  async open(ctx) {
    const s = new Serve();
    await s.start();
    await s.call("add_project", { path: s.project });
    const sid = crypto.randomUUID();
    await s.call("send_msg", sendArgs(sid, s.project, "P0", true));
    await s.settle();
    return { s, sid, bug: ctx.bug };
  },
  async act(app, a) {
    const { s, sid } = app;
    switch (a.op) {
      case "send":
        try {
          const out = await s.call("send_msg", sendArgs(sid, s.project, a.text!, false));
          return { queued: out?.queued?.text ?? null };
        } catch (e: any) {
          return { err: String(e.message).slice(0, 200) };
        }
      case "cancel": {
        const out = await s.call("cancel_queued", { sessionId: sid });
        if (app.bug === BUG && out?.text) await s.call("send_msg", sendArgs(sid, s.project, out.text, false));
        return { cancelled: out?.text ?? null };
      }
      case "toolStart":
        s.ctl(sid, "tool_start");
        return null;
      case "toolEnd":
        s.ctl(sid, "tool_end");
        return null;
      case "result":
        s.ctl(sid, "result");
        return null;
      case "crash":
        s.ctl(sid, "exit");
        return null;
      case "stop":
        try {
          await s.call("interrupt_session", { sessionId: sid });
        } catch {}
        return null;
    }
  },
  settle: (app) => app.s.settle(),
  observe(app) {
    const { s, sid } = app;
    const fake = s.fakeState(sid);
    const queue = s.events("queue_changed").filter((q) => q.sessionId === sid).at(-1)?.queued ?? [];
    const status = s.events("session_status").filter((q) => q.sessionId === sid).at(-1)?.status ?? null;
    const delivered = s
      .stdinLines(sid)
      .filter((l) => l?.type === "user")
      .map((l) => (typeof l.message.content === "string" ? l.message.content : JSON.stringify(l.message.content)));
    const logged = s
      .sessionLog(sid)
      .filter((e) => e.payload?.type === "user_message")
      .map((e) => e.payload.text);
    const alive = s.childAlive(sid);
    return {
      fake: fake && { turnOpen: fake.turnOpen, tools: fake.tools.length },
      alive,
      queue: queue.map((q: any) => q.text),
      status,
      delivered,
      logged,
    };
  },
  close: (app) => app.s.close(),
});

/** The token a prompt carries, wherever it ended up inside the text. */
const tokens = (texts: string[]) => texts.flatMap((t) => t.match(/\bP\d+\b/g) ?? []);

export default test<Act, State, { sessions: typeof sessions }>({
  id: "message-queue",
  bug: BUG,
  description: "Queued sends, cancel, flush at tool result and turn end, child death",
  maxSteps: 12,
  concurrency: 2,
  hosts: { sessions },
  state: () => ({ n: 1, accepted: [], stepOf: {}, cancelled: [] }),
  choices(w): Choice<Act>[] {
    const snap = w.snapshots.sessions as any;
    const out: Choice<Act>[] = [
      choice<Act>({ op: "send" }, 5),
      choice<Act>({ op: "cancel" }, 2),
    ];
    if (snap?.fake?.turnOpen && snap.alive) {
      out.push(choice<Act>({ op: "result" }, 3));
      out.push(choice<Act>({ op: "toolStart" }, 2));
      if (snap.fake.tools > 0) out.push(choice<Act>({ op: "toolEnd" }, 2));
      out.push(choice<Act>({ op: "crash" }, 1));
      out.push(choice<Act>({ op: "stop" }, 1));
    }
    return out;
  },
  act(w, a) {
    // Minted here, not in choices: two sends drawn into one round would
    // otherwise carry the same token.
    if (a.op === "send") a = { op: "send", text: `P${w.state.n++}` };
    w.hosts.sessions.send(a);
  },
  reply(w, sent, reply) {
    const a = sent.action as Act;
    const r = reply as Reply;
    if (a.op === "send" && r && !r.err) {
      w.state.accepted.push(a.text!);
      w.state.stepOf[a.text!] = sent.step;
    }
    if (a.op === "cancel" && r?.cancelled) {
      const tok = tokens([r.cancelled])[0];
      assert(!!tok, "cancel-returns-a-prompt", `cancel handed back ${JSON.stringify(r.cancelled)}`);
      assert(!w.state.cancelled.includes(tok), "cancelled-once", `${tok} was handed back twice`);
      w.state.cancelled.push(tok);
    }
  },
  check(w) {
    const snap = w.snapshots.sessions as any;
    if (!snap) return;
    const delivered = tokens(snap.delivered);
    const logged = tokens(snap.logged);
    const { accepted, cancelled } = w.state;

    const dup = delivered.find((t, i) => delivered.indexOf(t) !== i);
    assert(!dup, "delivered-once", `${dup} reached the agent twice: ${delivered.join(",")}`);
    const ghost = cancelled.find((t) => delivered.includes(t));
    assert(!ghost, "cancelled-never-delivered", `${ghost} was cancelled and still reached the agent`);
    const loggedDup = logged.find((t, i) => logged.indexOf(t) !== i);
    assert(!loggedDup, "logged-once", `${loggedDup} has two user_message rows: ${logged.join(",")}`);
    const cancelledLogged = cancelled.find((t) => logged.includes(t));
    assert(!cancelledLogged, "cancelled-not-logged", `${cancelledLogged} was cancelled but is in the log`);

    // A prompt sent in an earlier step reaches the agent before one sent in a
    // later step. Two sends in one round may land either way round.
    const seen = delivered.filter((t) => t in w.state.stepOf);
    for (let i = 1; i < seen.length; i++) {
      const [a, b] = [seen[i - 1], seen[i]];
      assert(w.state.stepOf[a] <= w.state.stepOf[b], "delivery-order",
        `${b} (step ${w.state.stepOf[b]}) reached the agent before ${a} (step ${w.state.stepOf[a]}): ${delivered.join(",")}`);
    }

    // At rest with no turn on the agent's side, nothing may be left waiting.
    const idle = !snap.alive || !snap.fake?.turnOpen;
    if (idle) {
      expect(snap.queue, "nothing-stranded-in-queue").toEqual([]);
      const lost = accepted.filter((t) => !cancelled.includes(t) && !logged.includes(t));
      expect(lost, "every-accepted-prompt-logged").toEqual([]);
      assert(snap.status !== "in_progress", "idle-not-busy", `agent idle but session reads ${snap.status}`);
    }
  },
});
