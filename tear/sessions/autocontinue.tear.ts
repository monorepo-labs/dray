// Auto-continue: a turn dies on the usage limit, Dray schedules `continue`,
// and the reader cancels it, turns it back on, or sends something first.
// The wait is a minute past the reset, so "time passes" is the server coming
// back after the reset with the schedule due, which `rearm` fires at once:
// the real path after an update restart. Real dray-serve, fake `claude`.
//
//   bunx tear test sessions/autocontinue.tear.ts --runs 40
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { assert, choice, expect, host, test, type Choice } from "@anomaly/tear/mbt";
import { Serve, sendArgs } from "./lib/serve.ts";

type Act =
  | { op: "send"; text?: string }
  | { op: "limit" }
  | { op: "result" }
  | { op: "cancelAuto" }
  | { op: "enableAuto" }
  | { op: "due" };

type Reply = { err?: string } | null;

interface App {
  s: Serve;
  sid: string;
  bug?: string;
}

interface State {
  n: number;
  limits: number;
  /** The schedule as it stood when each step began, for the step's `due`. */
  before: Record<number, { at: string | null; off: boolean }>;
  dueStep: number;
  continuesBefore: Record<number, number>;
  /** The reader's own switch: Cancel pressed and not turned back on since the last limit. */
  readerOff: boolean;
}

/** `--plant-bug`: a cancel the server never hears of. App code is not touched. */
const BUG = "cancel-lost";
// 2100-01-01: always in the future, so `schedule` never skips it as stale.
const RESETS_AT = 4102444800;

/** Moves the session's scheduled continue into the past, with the server down. */
function makeDue(s: Serve, sid: string) {
  const path = join(s.home, "sessions", "index.json");
  const raw = JSON.parse(readFileSync(path, "utf8"));
  const items = Array.isArray(raw) ? raw : raw.sessions;
  for (const item of items) {
    if (item.sessionId === sid && item.continueAt) item.continueAt = "2001-01-01T00:00:00Z";
  }
  writeFileSync(path, JSON.stringify(raw));
}

const limited = host<App, Act, Reply, unknown>({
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
    try {
      switch (a.op) {
        case "send":
          await s.call("send_msg", sendArgs(sid, s.project, a.text!, false));
          return null;
        case "limit":
          s.ctl(sid, `limit ${RESETS_AT}`);
          return null;
        case "result":
          s.ctl(sid, "result");
          return null;
        case "cancelAuto":
          if (app.bug !== BUG) await s.call("set_auto_continue", { sessionId: sid, on: false });
          return null;
        case "enableAuto":
          await s.call("set_auto_continue", { sessionId: sid, on: true });
          return null;
        case "due":
          s.kill();
          await new Promise((r) => setTimeout(r, 100));
          makeDue(s, sid);
          await s.restart();
          return null;
      }
    } catch (e: any) {
      return { err: String(e.message).slice(0, 200) };
    }
  },
  settle: (app) => app.s.settle(250),
  observe(app) {
    const { s, sid } = app;
    const item = s.index().find((i) => i.sessionId === sid);
    const continues = s
      .stdinLines(sid)
      .filter((l) => l?.type === "user" && l.message?.content === "continue").length;
    return {
      continueAt: item?.continueAt ?? null,
      continueOff: !!item?.continueOff,
      continues,
      turnOpen: s.childAlive(sid) && !!s.fakeState(sid)?.turnOpen,
    };
  },
  close: (app) => app.s.close(),
});

export default test<Act, State, { limited: typeof limited }>({
  id: "auto-continue",
  bug: BUG,
  description: "Usage-limit continue: scheduled, cancelled, re-enabled, superseded by a send, fired after a restart",
  maxSteps: 10,
  // One action a step: a `due` restarts the server, which nothing can overlap.
  hosts: { limited },
  state: () => ({ n: 1, limits: 0, before: {}, dueStep: -1, continuesBefore: {}, readerOff: false }),
  choices(w): Choice<Act>[] {
    const snap = w.snapshots.limited as any;
    if (!snap) return [];
    const out: Choice<Act>[] = [choice<Act>({ op: "send" }, 1)];
    if (snap.turnOpen) {
      out.push(choice<Act>({ op: "limit" }, 3));
      out.push(choice<Act>({ op: "result" }, 1));
    }
    if (snap.continueAt) {
      out.push(choice<Act>({ op: w.state.readerOff ? "enableAuto" : "cancelAuto" }, 2));
      out.push(choice<Act>({ op: "due" }, 3));
    }
    return out;
  },
  act(w, a) {
    const snap = w.snapshots.limited as any;
    if (a.op === "send") a = { op: "send", text: `P${w.state.n++}` };
    // A new limit schedules a fresh continue, on, whatever was pressed before.
    if (a.op === "limit") (w.state.limits++, (w.state.readerOff = false));
    if (a.op === "cancelAuto") w.state.readerOff = true;
    if (a.op === "enableAuto") w.state.readerOff = false;
    if (a.op === "due") {
      w.state.dueStep = w.step;
      w.state.before[w.step] = { at: snap.continueAt, off: snap.continueOff };
      w.state.continuesBefore[w.step] = snap.continues;
    }
    w.hosts.limited.send(a);
  },
  check(w) {
    const snap = w.snapshots.limited as any;
    if (!snap) return;
    assert(snap.continues <= w.state.limits, "one-continue-per-limit",
      `${snap.continues} continues sent for ${w.state.limits} limits hit`);
    if (w.state.dueStep === w.step) {
      const before = w.state.before[w.step];
      const sent = snap.continues - w.state.continuesBefore[w.step];
      expect(sent, "due-continue-sent-iff-on").toEqual(before.at && !w.state.readerOff ? 1 : 0);
      expect(snap.continueAt, "due-continue-cleared").toEqual(null);
    }
  },
});
