import { readFileSync } from "node:fs";

import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://localhost/${encodeURIComponent(p)}`,
  invoke: async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    if (cmd === "server_invoke") {
      const inner = (args as { cmd: string }).cmd;
      if (inner === "list_projects") return [{ path: "/root/app", name: "app" }];
      if (inner === "get_session_by_id") return new Promise(() => {});
    }
    return null;
  },
}));
const tauriListeners = new Map<string, (e: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, cb: (e: { payload: unknown }) => void) => {
    tauriListeners.set(name, cb);
    return () => {};
  },
}));

const { APP_COMMANDS, CANCELLED, displayPath, fileSrc, invoke, listen, noteSession, qualify, qualifyPaths, qualifyRecord, serverOfSession, splitPath } = await import("./transport");

beforeEach(() => {
  calls.length = 0;
});

describe("paths", () => {
  it("round-trips a remote path and leaves a local one alone", () => {
    expect(qualify("/root/app", "vps1")).toBe("dray://vps1/root/app");
    expect(splitPath("dray://vps1/root/app")).toEqual({ server: "vps1", path: "/root/app" });
    expect(displayPath("dray://vps1/root/app")).toBe("/root/app");
    expect(qualify("/Users/me/app", "local")).toBe("/Users/me/app");
    expect(qualify("src/a.ts", "vps1")).toBe("src/a.ts");
  });

  it("keeps a token out of a remote file's URL", () => {
    expect(fileSrc("dray://vps1/x/a.png")).toBe("drayserver://localhost/?server=vps1&path=%2Fx%2Fa.png");
  });
});

describe("noteSession", () => {
  it("lets This Mac's own word on a session undo a note that sent it elsewhere", () => {
    noteSession("t1", "machine:mac");
    expect(serverOfSession("t1")).toBe("machine:mac");
    noteSession("t1", "local");
    expect(serverOfSession("t1")).toBe("local");
  });

  it("qualifies a row drawn from afar without noting its session", () => {
    qualifyPaths({ sessionId: "t2", cwd: "/r" }, "vps1");
    expect(serverOfSession("t2")).toBe("local");
    qualifyRecord({ sessionId: "t2", cwd: "/r" }, "vps1");
    expect(serverOfSession("t2")).toBe("vps1");
  });
});

describe("invoke", () => {
  it("sends a local core call to this Mac's server, and an app call to Tauri", async () => {
    await invoke("work_status", { cwd: "/Users/me/app" });
    expect(calls).toEqual([
      { cmd: "server_invoke", args: { server: "local", cmd: "work_status", args: { cwd: "/Users/me/app" } } },
    ]);
    await invoke("check_update", {});
    expect(calls[1]).toEqual({ cmd: "check_update", args: {} });
  });

  it("lists exactly the commands the app registers", () => {
    const lib = readFileSync(new URL("../../src-tauri/src/lib.rs", import.meta.url), "utf8");
    const block = lib.slice(lib.indexOf("generate_handler!["), lib.indexOf("])", lib.indexOf("generate_handler![")));
    const registered = [...block.matchAll(/^\s+(?:[a-z_]+::)*([a-z_]+),$/gm)].map((m) => m[1]);
    expect(new Set(registered)).toEqual(APP_COMMANDS);
  });

  it("routes by a qualified argument and unwraps it", async () => {
    await invoke("send_msg", { sessionId: "s1", cwd: "dray://vps1/root/app", attachmentPaths: [] });
    expect(calls[0]).toEqual({
      cmd: "server_invoke",
      args: { server: "vps1", cmd: "send_msg", args: { sessionId: "s1", cwd: "/root/app", attachmentPaths: [] } },
    });
    // The session learned its server, so the next call needs no path.
    expect(serverOfSession("s1")).toBe("vps1");
    await invoke("interrupt_session", { sessionId: "s1" });
    expect((calls[1].args as { server: string }).server).toBe("vps1");
  });

  it("keeps a Mac-side command local whatever session it names", async () => {
    await invoke("notify_session", { sessionId: "s1" });
    expect(calls[0].cmd).toBe("notify_session");
  });

  it("refuses one call naming two servers", async () => {
    await expect(invoke("x", { a: "dray://one/a", b: "dray://two/b" })).rejects.toThrow(/two servers/);
  });

  it("drops an aborted read at once and tells the app which call to cancel", async () => {
    const abort = new AbortController();
    const read = invoke("get_session_by_id", { sessionId: "s9" }, "vps1", abort.signal);
    abort.abort();
    await expect(read).rejects.toBe(CANCELLED);
    const ticket = (calls[0].args as { ticket: string }).ticket;
    expect(ticket).toBeTruthy();
    expect(calls[1]).toEqual({ cmd: "server_cancel", args: { ticket } });
  });

  it("sends nothing for a call answered before the abort", async () => {
    const abort = new AbortController();
    await invoke("list_projects", {}, "vps1", abort.signal);
    abort.abort();
    expect(calls.map((c) => c.cmd)).toEqual(["server_invoke"]);
  });

  it("qualifies the paths a remote answer carries", async () => {
    expect(await invoke("list_projects", {}, "vps1")).toEqual([{ path: "dray://vps1/root/app", name: "app" }]);
  });
});

describe("listen", () => {
  const emit = (event: string) =>
    tauriListeners.get("server_event")?.({ payload: { server: "local", event, payload: null } });

  it("keeps the same callback listened twice when one of them unlistens", async () => {
    // StrictMode's double effect: one stable callback, the first cleanup
    // landing after the second listen.
    const heard: string[] = [];
    const reload = () => void heard.push("reload");
    const first = await listen("drafts_changed", reload);
    await listen("drafts_changed", reload);
    first();
    emit("drafts_changed");
    expect(heard).toEqual(["reload"]);
  });

  it("leaves listeners registered since alone when an old set empties", async () => {
    const heard: string[] = [];
    const old = await listen("doc_changed", () => void heard.push("old"));
    old();
    const fresh = await listen("doc_changed", () => void heard.push("fresh"));
    old();
    emit("doc_changed");
    expect(heard).toEqual(["fresh"]);
    fresh();
  });

  it("delivers a batch in order, past a listener that throws", async () => {
    const failed = vi.fn();
    vi.stubGlobal("reportError", failed);
    const heard: unknown[] = [];
    const off = await listen("doc_changed", ({ payload, server }) => {
      if (payload === "bad") throw new Error("no");
      heard.push([server, payload]);
    });
    const events = ["a", "bad", "b"].map((payload) => ({ server: "vps1", event: "doc_changed", payload }));
    tauriListeners.get("server_events")?.({ payload: events });
    expect(heard).toEqual([["vps1", "a"], ["vps1", "b"]]);
    expect(failed).toHaveBeenCalledOnce();
    off();
    vi.unstubAllGlobals();
  });
});
