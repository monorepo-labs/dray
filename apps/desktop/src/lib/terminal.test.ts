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
}));
vi.mock("@/lib/servers", () => ({
  onServerConnected: (l: (server: string) => void) => {
    reconnect = l;
    return () => {};
  },
}));
vi.mock("@/lib/tabOrder", () => ({ pushClosedTab: () => {} }));
vi.mock("@/lib/terminalEngine", () => ({ createEngine: () => null }));

const { closeElsewhere, closeTerminal, homeTerminal, openTerminal } = await import("./terminal");

const tab = { key: homeTerminal("vps"), server: "vps", home: true };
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
    openTerminal("s4", { key: homeTerminal("local"), server: "local", home: true }, true);
    closeElsewhere("s4");
    expect(closes).toHaveLength(0);
  });
});
