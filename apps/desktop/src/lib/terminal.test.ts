import { beforeEach, describe, expect, it, vi } from "vitest";

type Close = { server: string; resolve: () => void; reject: () => void };
const closes: Close[] = [];
let reconnect: ((server: string) => void) | null = null;

vi.mock("@/lib/transport", () => ({
  invoke: (cmd: string, _args: unknown, server: string) => {
    if (cmd !== "terminal_close") return Promise.resolve(null);
    return new Promise<void>((resolve, reject) => closes.push({ server, resolve, reject: () => reject(new Error("away")) }));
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
