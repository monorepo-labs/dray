import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentEvent } from "@/types/events";

const invoke = vi.fn(async (..._args: unknown[]): Promise<unknown> => null);
let connected = new Set<string>();
let asleep = new Set<string>();
let reconnect: (server: string) => void = () => {};
const woken: string[] = [];

vi.mock("@/lib/transport", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  serverOfSession: (id: string) => (id.startsWith("box:") ? "box" : "local"),
}));
vi.mock("@/lib/servers", () => ({
  serverConnected: (id: string) => id === "local" || connected.has(id),
  onServerConnected: (listener: (server: string) => void) => {
    reconnect = listener;
    return () => {};
  },
}));
vi.mock("@/lib/boat", () => ({
  wakeIfAsleep: async (id: string) => {
    if (!asleep.has(id)) return false;
    woken.push(id);
    asleep.delete(id);
    connected.add(id);
    return true;
  },
}));

const { answerCard, answerHeld, answerSecretCard, onHeldClose, resetHeld } = await import("@/lib/heldAnswers");

const settle = () => new Promise((r) => setTimeout(r, 0));
const closed: AgentEvent[] = [];
onHeldClose((e) => closed.push(e));

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async () => null);
  resetHeld();
  connected = new Set();
  asleep = new Set();
  closed.length = 0;
  woken.length = 0;
});

const permission = (requestId: string) => ({ kind: "permission" as const, sessionId: "box:task", requestId });
const secret = (requestId: string, name: string) => ({ kind: "secret" as const, sessionId: "box:task", requests: [{ requestId, name }] });

describe("heldAnswers", () => {
  it("sends straight away where the server is up", async () => {
    connected.add("box");
    await answerCard("respond_permission", { requestId: "p1" }, permission("p1"));
    expect(invoke).toHaveBeenCalledWith("respond_permission", { requestId: "p1" }, "box");
    expect(closed).toEqual([]);
    expect(answerHeld("p1")).toBe(false);
  });

  it("closes the card at once while the server is down, and sends once it is back", async () => {
    await answerCard("respond_permission", { requestId: "p1" }, permission("p1"));
    expect(invoke).not.toHaveBeenCalled();
    expect(closed.map((e) => e.payload)).toEqual([
      { type: "permission_decided", requestId: "p1", toolUseId: "", behavior: "deny", label: "", automatic: true },
    ]);
    expect(answerHeld("p1")).toBe(true);

    reconnect("box");
    await settle();
    expect(invoke).toHaveBeenCalledWith("respond_permission", { requestId: "p1" }, "box");
    expect(answerHeld("p1")).toBe(false);
  });

  it("holds a call that lost its connection on the way, and drops one refused once back", async () => {
    connected.add("box");
    invoke.mockRejectedValueOnce("box is not connected");
    await answerSecretCard("answer_secret_request", { requestId: "s1" }, secret("s1", "GH_TOKEN"), true);
    expect(closed.map((e) => e.payload)).toEqual([{ type: "secret_answered", requestId: "s1", name: "GH_TOKEN", outcome: "withdrawn" }]);

    invoke.mockRejectedValueOnce("this card is already closed");
    reconnect("box");
    await settle();
    expect(answerHeld("s1")).toBe(false);
  });

  it("holds an answer the connection dropped under, and through a second drop while resending", async () => {
    const lost = "lost the connection to box";
    connected.add("box");
    invoke.mockRejectedValueOnce(lost);
    await answerCard("respond_permission", { requestId: "p2" }, permission("p2"));
    expect(answerHeld("p2")).toBe(true);

    invoke.mockRejectedValueOnce(lost);
    reconnect("box");
    await settle();
    expect(answerHeld("p2")).toBe(true);

    reconnect("box");
    await settle();
    expect(invoke).toHaveBeenCalledTimes(3);
    expect(answerHeld("p2")).toBe(false);
  });

  it("keeps a refusal that is not about reaching the server", async () => {
    connected.add("box");
    invoke.mockRejectedValueOnce("paste the value first");
    await expect(answerCard("answer_questions", {}, permission("q1"))).rejects.toBe("paste the value first");
    expect(closed).toEqual([]);
  });

  it("wakes a stopped sandbox for a value instead of holding it", async () => {
    asleep.add("box");
    await answerSecretCard("answer_secret_request", { requestId: "s2", value: "v" }, secret("s2", "GH_TOKEN"), false);
    expect(woken).toEqual(["box"]);
    expect(invoke).toHaveBeenCalledWith("answer_secret_request", { requestId: "s2", value: "v" }, "box");
    expect(closed).toEqual([]);
  });
});
