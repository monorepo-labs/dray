import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot } from "@/types/events";

/// Two servers' ends of a move, as `bots/transfer.rs` keeps them.
type Side = { bots: string[]; moving?: string; left: string[]; arriving: string[]; down?: boolean };
let sides: Record<string, Side>;
/// Commands whose answer is lost after the server did them, once each.
let lostAnswers: Set<string>;
let dies: string | null;
/// The new server's link drops the moment the old one lets the bot go.
let cut: boolean;
const calls: string[] = [];

const never = new Promise<never>(() => {});

async function server(id: string, cmd: string, args: Record<string, string>): Promise<unknown> {
  const s = sides[id];
  if (s.down) throw `${id} is not connected`;
  calls.push(`${id}:${cmd}`);
  if (dies === cmd) return never;
  const answer = run(s, cmd, args);
  if (lostAnswers.delete(cmd)) throw "the connection closed before the server answered";
  return answer;
}

function run(s: Side, cmd: string, args: Record<string, string>): unknown {
  switch (cmd) {
    case "begin_bot_move":
      s.moving = args.moveId;
      return { path: "/pack", bytes: 1 };
    case "receive_bot_move":
      s.arriving.push(args.moveId);
      return null;
    case "leave_bot_move":
      if (s.moving !== args.moveId) throw "The move was cut off. Move it again.";
      s.moving = undefined;
      s.left.push(args.moveId);
      s.bots = [];
      sides.b.down = cut;
      return { kept: false, tasks: 0 };
    case "drop_bot_move":
      if (s.left.includes(args.moveId)) return { kept: false, tasks: 0 };
      s.moving = undefined;
      s.arriving = s.arriving.filter((m) => m !== args.moveId);
      return null;
    case "finish_bot_move":
      if (!s.bots.includes("dev")) s.bots.push("dev");
      return bot("new", "/new/dev");
    default:
      return [];
  }
}

const bot = (id: string, path: string) => ({ id, name: "Dev", path, created: "" }) as Bot;

const live = new Set<(e: { server: string }) => void>();
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  serverOfPath: () => "local",
  serverOfSession: () => "local",
  listen: async (_: string, l: (e: { server: string }) => void) => {
    live.add(l);
    return () => live.delete(l);
  },
  invoke: (cmd: string, args: Record<string, string>, id: string) => {
    if (cmd === "carry_bot") return dies === cmd ? never : Promise.resolve("/landed");
    if (cmd === "list_session_index_items") {
      const here = sides[id].bots.length > 0;
      const row = id === "a" ? ["old", "/old/dev"] : ["there", "/new/dev"];
      return Promise.resolve(here ? [{ sessionId: row[0], cwd: row[1], created: "", archived: false }] : []);
    }
    return server(id, cmd, args);
  },
}));
vi.mock("@/lib/servers", () => ({ remoteServers: () => [], subscribeServers: () => () => {}, serverName: (id: string) => id }));
vi.mock("@/lib/boat", () => ({ wakeIfAsleep: async () => false }));

const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
});

let { readDraft, writeDraft } = await import("@/hooks/useDraft");
let { moveBot, watchBotMoves } = await import("./botMove");

const open = () => JSON.parse(store.get("dray.botMoves") ?? "[]").length;
const where = () => Object.entries(sides).flatMap(([id, s]) => (s.bots.length ? [id] : []));
const connects = (id: string) => live.forEach((l) => l({ server: id }));
const settled = () => vi.waitFor(() => expect(open()).toBe(0));

/// The app quits and comes back: what it held in memory is gone.
async function relaunch() {
  dies = null;
  live.clear();
  vi.resetModules();
  ({ readDraft, writeDraft } = await import("@/hooks/useDraft"));
  ({ moveBot, watchBotMoves } = await import("./botMove"));
  watchBotMoves();
}

beforeEach(async () => {
  sides = { a: { bots: ["dev"], left: [], arriving: [] }, b: { bots: [], left: [], arriving: [] } };
  lostAnswers = new Set();
  dies = null;
  cut = false;
  calls.length = 0;
  store.clear();
});

const go = () => moveBot(bot("old", "/old/dev"), "a", "b");

describe("moving a bot", () => {
  it("lands it, with what was half written to it", async () => {
    writeDraft("old", "half a sent");
    expect((await go()).id).toBe("new");
    expect([where(), open()]).toEqual([["b"], 0]);
    expect([readDraft("old"), readDraft("there")]).toEqual(["", "half a sent"]);
  });

  it("puts it back where a step is refused", async () => {
    lostAnswers.add("receive_bot_move");
    await expect(go()).rejects.toContain("closed");
    expect([where(), open(), sides.a.moving, sides.b.arriving]).toEqual([["a"], 0, undefined, []]);
  });

  it("finishes where the old server let it go and only the answer was lost", async () => {
    lostAnswers.add("leave_bot_move");
    expect((await go()).id).toBe("new");
    expect([where(), open()]).toEqual([["b"], 0]);
  });

  it.each(["begin_bot_move", "carry_bot", "receive_bot_move"])("undoes one the app quit in at %s", async (step) => {
    dies = step;
    void go();
    await vi.waitFor(() => expect(open()).toBe(1));
    await new Promise((r) => setTimeout(r));
    await relaunch();
    await settled();
    expect([where(), sides.a.moving, sides.b.arriving]).toEqual([["a"], undefined, []]);
  });

  it("finishes one the app quit in once the old server let it go", async () => {
    dies = "finish_bot_move";
    void go();
    await vi.waitFor(() => expect(calls).toContain("b:finish_bot_move"));
    expect(where()).toEqual([]);
    await relaunch();
    await settled();
    expect(where()).toEqual(["b"]);
  });

  it("finishes once the new server is back, and says so meanwhile", async () => {
    watchBotMoves();
    writeDraft("old", "half a sent");
    cut = true;
    await expect(go()).rejects.toBe("Dev is still moving: b is not connected");
    expect([where(), open()]).toEqual([[], 1]);
    // Written to the old bot since, kept for its tasks: that one's to read.
    writeDraft("old", "for the local one");
    sides.b.down = false;
    connects("b");
    await settled();
    expect(where()).toEqual(["b"]);
    expect([readDraft("old"), readDraft("there")]).toEqual(["for the local one", "half a sent"]);
  });
});
