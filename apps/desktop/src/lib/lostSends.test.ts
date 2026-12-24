import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentEvent } from "@/types/events";

const invoke = vi.fn(async (..._args: unknown[]): Promise<unknown> => null);
const connected = new Set<string>();

vi.mock("@/lib/transport", () => ({ invoke: (...args: unknown[]) => invoke(...args), serverOfSession: () => "box" }));
vi.mock("@/lib/servers", () => ({ serverConnected: (id: string) => connected.has(id), onServerConnected: () => () => {} }));
vi.mock("@/lib/boat", () => ({ wakeIfAsleep: async () => false }));

const { messageLanded, messageUnsure, resetLostSends, sendAnswered, sendingMessage, startOnce, unsureStart, wordsOf } =
  await import("@/lib/lostSends");

const LOST = "lost the connection to box";
const prompt = (id: string, text: string, images = 0) =>
  ({ id, payload: { type: "user_message", text, images: Array(images).fill({}), from: null } }) as unknown as AgentEvent;

beforeEach(() => {
  resetLostSends();
  invoke.mockReset();
  connected.clear();
  connected.add("box");
  vi.useRealTimers();
});

describe("a message whose reply was lost", () => {
  it("is asked after only where the server never answered", () => {
    sendingMessage("s", "hi", []);
    expect(messageUnsure("s", "other")).toBe(false);
    sendAnswered("s", LOST);
    expect(messageUnsure("s", "hi")).toBe(true);
    sendAnswered("s", "This task is settled.");
    expect(messageUnsure("s", "hi")).toBe(false);
    sendingMessage("s", "hi", []);
    sendAnswered("s");
    expect(messageUnsure("s", "hi")).toBe(false);
  });

  it("landed where the log holds it after what was held, or the queue does", () => {
    sendingMessage("s", "ok", ["old", "q1"]);
    const landed = (logged: AgentEvent[], queued: { id: string; text: string }[] = []) =>
      messageLanded("s", "ok", false, queued, logged);
    expect(landed([prompt("old", "ok")])).toBe(false);
    expect(landed([prompt("old", "ok"), prompt("new", "ok")])).toBe(true);
    expect(landed([prompt("old", "ok"), prompt("new", "ok then")])).toBe(false);
    expect(landed([], [{ id: "q1", text: "ok" }])).toBe(false);
    expect(landed([], [{ id: "q2", text: "ok" }])).toBe(true);
  });

  it("with a file attached is known by its words and the file beside them", () => {
    const words = wordsOf("look", ["/a.png"]);
    sendingMessage("s", words, []);
    expect(messageUnsure("s", "look")).toBe(false);
    expect(messageLanded("s", "look", true, [], [prompt("n", "look")])).toBe(false);
    expect(messageLanded("s", "look", true, [], [prompt("n", "look", 1)])).toBe(true);
    expect(messageLanded("s", "look", true, [], [prompt("n", "look\n\n@/a.txt")])).toBe(true);
  });
});

describe("a start whose reply was lost", () => {
  const start = (sessionId: string, send: () => Promise<unknown>, words = "w") => startOnce("issue", words, "box", sessionId, send);
  const lose = () => start("a", () => Promise.reject(LOST)).catch((e) => e);

  it("opens the task it made rather than making another", async () => {
    await lose();
    const made = { sessionId: "a", status: "in_progress", events: [prompt("p", "w")] };
    invoke.mockResolvedValueOnce(made);
    const send = vi.fn(async () => "second");
    expect(await start("b", send)).toBe(made);
    expect(send).not.toHaveBeenCalled();
    expect(await start("c", send)).toBe("second");
  });

  it("goes again where nothing was made, the words differ or the server refused it", async () => {
    await lose();
    invoke.mockResolvedValueOnce(null);
    expect(await start("b", async () => "again")).toBe("again");
    await lose();
    expect(await start("c", async () => "other", "x")).toBe("other");
    await start("d", () => Promise.reject("no such branch")).catch(() => {});
    expect(unsureStart("issue", "w")).toBe(null);
  });

  it("waits for one whose row is there and whose prompt is not", async () => {
    vi.useFakeTimers();
    await lose();
    invoke.mockResolvedValue({ sessionId: "a", status: "idle", events: [] });
    const send = vi.fn(async () => "again");
    await expect(start("b", send)).rejects.toThrow("still starting");
    expect(send).not.toHaveBeenCalled();
    vi.advanceTimersByTime(61_000);
    expect(await start("c", send)).toBe("again");
  });

  it("is not asked after while its server is down", async () => {
    await lose();
    connected.clear();
    expect(unsureStart("issue", "w")).toBe(null);
  });
});
