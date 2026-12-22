import { beforeEach, describe, expect, it, vi } from "vitest";

type Close = { server: string; sessionId: string; resolve: () => void; reject: () => void };
const closes: Close[] = [];
let reconnect: ((server: string) => void) | null = null;

vi.mock("@/lib/transport", () => ({
  invoke: (cmd: string, args: { sessionId: string }, server: string) => {
    if (cmd !== "terminal_close") return Promise.resolve(null);
    return new Promise<void>((resolve, reject) =>
      closes.push({ server, sessionId: args.sessionId, resolve, reject: () => reject(new Error("away")) }),
    );
  },
  listen: async () => () => {},
  serverOfSession: () => "local",
  LOCAL: "local",
}));
vi.mock("@/lib/servers", () => ({
  onServerConnected: (l: (server: string) => void) => {
    reconnect = l;
    return () => {};
  },
  // `old` predates numbered terminals.
  remoteServers: () => [
    { id: "vps", terminalTabs: true },
    { id: "old", terminalTabs: false },
    { id: "far", terminalTabs: true },
  ],
}));
vi.mock("@/lib/tabOrder", () => ({ pushClosedTab: () => {} }));
vi.mock("@/lib/terminalEngine", () => ({ createEngine: () => null }));

const { closeElsewhere, closeTerminal, homeTerminal, newTerminal, openTerminal, tabOf, terminalLabel } = await import("./terminal");

const tab = { key: homeTerminal("vps"), server: "vps", home: true, n: 1 };
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  closes.length = 0;
});

describe("closing a shell on another machine", () => {
  it("sends a close refused while the machine was away again once it is back", async () => {
    openTerminal("s1", tab, true);
    closeElsewhere("s1");
    expect(closes).toHaveLength(1);
    closes[0].reject();
    await settle();
    reconnect?.("vps");
    expect(closes).toHaveLength(2);
    closes[1].resolve();
    await settle();
    reconnect?.("vps");
    expect(closes).toHaveLength(2);
  });

  it("never resends a close for a tab reopened while that close was out", async () => {
    openTerminal("s2", tab, true);
    closeTerminal("s2", tab.key);
    openTerminal("s2", tab, true);
    closes[0].reject();
    await settle();
    reconnect?.("vps");
    expect(closes).toHaveLength(1);
  });

  it("drops a queued close once the tab is reopened", async () => {
    openTerminal("s3", tab, true);
    closeTerminal("s3", tab.key);
    closes[0].reject();
    await settle();
    openTerminal("s3", tab, true);
    reconnect?.("vps");
    expect(closes).toHaveLength(1);
  });

  it("leaves the session's own machine to its own server", () => {
    openTerminal("s4", { key: homeTerminal("local"), server: "local", home: true, n: 1 }, true);
    closeElsewhere("s4");
    expect(closes).toHaveLength(0);
  });

  it("ends every terminal the session has on another machine", () => {
    openTerminal("s5", newTerminal("s5", "vps", true), true);
    openTerminal("s5", newTerminal("s5", "vps", true), true);
    closeElsewhere("s5");
    expect(closes.map((c) => c.server)).toEqual(["vps", "vps"]);
  });
});

describe("numbering a row's terminals", () => {
  it("opens a new tab on every pick, on the lowest number free", () => {
    const first = newTerminal("n1", "local", false);
    openTerminal("n1", first, true);
    const second = newTerminal("n1", "local", false);
    openTerminal("n1", second, true);
    expect([first.key, second.key]).toEqual(["terminal", "terminal#2"]);
    expect([terminalLabel(first), terminalLabel(second)]).toEqual(["Terminal", "Terminal 2"]);
    closeTerminal("n1", first.key);
    expect(newTerminal("n1", "local", false).n).toBe(1);
  });

  it("numbers each machine and kind on its own", () => {
    openTerminal("n2", newTerminal("n2", "local", false), true);
    expect(newTerminal("n2", "vps", true)).toEqual({ key: "terminal:home:vps", server: "vps", home: true, n: 1 });
  });

  it("keeps one tab per kind on a server that cannot number them", () => {
    const first = newTerminal("n3", "old", true);
    openTerminal("n3", first, true);
    expect(newTerminal("n3", "old", true)).toEqual(first);
  });

  it("reads a key back to its tab", () => {
    expect(tabOf("r", "terminal#3")).toEqual({ key: "terminal#3", server: "local", home: false, n: 3 });
    expect(tabOf("r", "terminal:home:vps#2")).toEqual({ key: "terminal:home:vps#2", server: "vps", home: true, n: 2 });
    expect(tabOf("r", "terminal")?.n).toBe(1);
    expect(tabOf("r", "files")).toBeNull();
  });
});

describe("a bot's task lit in its row", () => {
  it("opens the task's own terminal on the task's machine", () => {
    expect(newTerminal("bot1", "far", false, "task1")).toEqual({
      key: "terminal:task:task1",
      server: "far",
      home: false,
      n: 1,
      session: "task1",
    });
    // Opened from the bot's row, it is the bot chat's own.
    expect(newTerminal("bot1", "local", false, "bot1")).toEqual({ key: "terminal", server: "local", home: false, n: 1 });
    // A machine's home stays the row's.
    expect(newTerminal("bot1", "local", true, "task1").session).toBeUndefined();
  });

  it("numbers after the task's shells in any row", () => {
    openTerminal("task2", newTerminal("task2", "far", false), true);
    expect(newTerminal("bot2", "far", false, "task2").n).toBe(2);
  });

  it("closes the task's shell, not the bot's", () => {
    const t = newTerminal("bot3", "far", false, "task3");
    openTerminal("bot3", t, true);
    closeTerminal("bot3", t.key);
    expect(closes.map((c) => [c.server, c.sessionId])).toEqual([["far", "task3"]]);
  });

  it("leaves the task's shell running when the bot's chat settles", () => {
    openTerminal("bot4", newTerminal("bot4", "far", false, "task4"), true);
    closeElsewhere("bot4");
    expect(closes).toHaveLength(0);
    expect(newTerminal("bot4", "far", false, "task4").n).toBe(1);
  });

  it("goes from the bot's row when its task settles", () => {
    openTerminal("bot5", newTerminal("bot5", "far", false, "task5"), true);
    closeElsewhere("task5");
    expect(newTerminal("bot5", "far", false, "task5").n).toBe(1);
  });

  it("reads its key back to the task", () => {
    expect(tabOf("bot", "terminal:task:t9#2")).toEqual({ key: "terminal:task:t9#2", server: "local", home: false, n: 2, session: "t9" });
  });
});
