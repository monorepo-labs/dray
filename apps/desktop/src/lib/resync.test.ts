import { describe, expect, it } from "vitest";
import type { AgentEvent, SessionSnapshot } from "@/types/events";
import { keepTranscript, takeTranscript } from "./keptTranscripts";
import { appendLive, caughtUp, mergeMissed, missedEvents, turnOver } from "./resync";

const ev = (id: string, seq: number) => ({ id, seq, payload: { type: "x" } }) as unknown as AgentEvent;

describe("mergeMissed", () => {
  it("puts what the read returned ahead of what arrived live during it", () => {
    const held = [ev("a", 1)];
    const current = [ev("a", 1), ev("live", 4)];
    const fresh = [ev("b", 2), ev("c", 3)];
    expect(mergeMissed(current, held, fresh).map((e) => e.id)).toEqual(["a", "b", "c", "live"]);
  });

  it("keeps the read's order for an event that arrived live and was also read", () => {
    const current = [ev("a", 1), ev("c", 3)];
    const fresh = [ev("b", 2), ev("c", 3)];
    expect(mergeMissed(current, [ev("a", 1)], fresh).map((e) => e.id)).toEqual(["a", "b", "c"]);
  });

  it("retires no prompt for a user message that already arrived live", () => {
    const user = (id: string, seq: number) => ({ id, seq, payload: { type: "user_message" } }) as unknown as AgentEvent;
    const pending = user("provisional:2", 9);
    const current = [ev("a", 1), pending, user("u1", 2)];
    const fresh = [user("u1", 2), ev("b", 3)];
    expect(mergeMissed(current, [ev("a", 1), pending], fresh).map((e) => e.id)).toEqual([
      "a",
      "provisional:2",
      "u1",
      "b",
    ]);
  });

  it("retires the pending row of a prompt sent during the read", () => {
    const said = (id: string, seq: number, text: string) =>
      ({ id, seq, payload: { type: "user_message", text, images: [] } }) as unknown as AgentEvent;
    const current = [ev("a", 1), said("provisional:1", 2, "hi")];
    const fresh = [ev("b", 2), said("u1", 3, "hi")];
    expect(mergeMissed(current, [ev("a", 1)], fresh).map((e) => e.id)).toEqual(["a", "b", "u1"]);
  });

  it("fills a kept copy back in log order around what arrived while it was evicted", () => {
    // Kept as [a, b]; `c` arrived live while evicted and was merged on return;
    // `e` arrived during the catch-up read, which answered what follows `b`.
    const kept = [ev("a", 1), ev("b", 2)];
    const current = [...kept, ev("c", 3), ev("e", 5)];
    const since = [ev("c", 3), ev("d", 4)];
    expect(mergeMissed(current, kept, since).map((e) => e.id)).toEqual(["a", "b", "c", "d", "e"]);
  });

  it("leaves an older page prepended during the read above what it held", () => {
    const kept = [ev("c", 3), ev("d", 4)];
    const current = [ev("a", 1), ev("b", 2), ...kept];
    expect(mergeMissed(current, kept, [ev("e", 5)]).map((e) => e.id)).toEqual(["a", "b", "c", "d", "e"]);
  });

  it("answers the same array when nothing was missed", () => {
    const current = [ev("a", 1)];
    expect(mergeMissed(current, current, [ev("a", 1)])).toBe(current);
  });
});

describe("catching up a session mid-turn", () => {
  const card = (id: string) => ({ id, seq: 9, payload: { type: "permission_requested" } }) as unknown as AgentEvent;

  it("keeps an open card, which no log read returns", () => {
    const held = [ev("a", 1), card("card")];
    expect(mergeMissed(held, held, [ev("b", 2)]).map((e) => e.id)).toEqual(["a", "card", "b"]);
  });

  it("keeps a card raised while the read was out, after what it returned", () => {
    const current = [ev("a", 1), card("card")];
    expect(mergeMissed(current, [ev("a", 1)], [ev("b", 2)]).map((e) => e.id)).toEqual(["a", "b", "card"]);
  });

  it("drops a live event the read's reply overtook", () => {
    const merged = mergeMissed([ev("a", 1)], [ev("a", 1)], [ev("b", 2)]);
    expect(appendLive(merged, ev("b", 2))).toBe(merged);
    expect(appendLive(merged, ev("c", 3)).map((e) => e.id)).toEqual(["a", "b", "c"]);
  });

  it("replaces a retry tick rather than piling them up", () => {
    const retry = (id: string, seq: number) => ({ id, seq, payload: { type: "api_retry" } }) as unknown as AgentEvent;
    const one = appendLive([ev("a", 1)], retry("r1", 2));
    expect(appendLive(one, retry("r2", 3)).map((e) => e.id)).toEqual(["a", "r2"]);
    expect(appendLive([retry("r1", 1), ev("b", 2)], retry("r2", 3)).map((e) => e.id)).toEqual(["r1", "b", "r2"]);
  });
});

describe("caughtUp", () => {
  const snap = (events: AgentEvent[]) => ({ sessionId: "s", events }) as unknown as SessionSnapshot;

  it("puts the read into its session and leaves the kept copies alone", () => {
    const held = [ev("a", 1)];
    expect(caughtUp([snap(held)], "s", held, [ev("b", 2)])[0].events.map((e) => e.id)).toEqual(["a", "b"]);
  });

  it("forgets the kept copy of a session evicted during the read", () => {
    keepTranscript(snap([ev("a", 1), ev("live", 4)]));
    expect(caughtUp([], "s", [ev("a", 1)], [ev("b", 2), ev("live", 4)])).toEqual([]);
    expect(takeTranscript("s")).toBeNull();
  });
});

describe("turnOver", () => {
  it("takes the word heard since the server connected", async () => {
    const read = () => Promise.reject(new Error("not asked"));
    expect(await turnOver(() => "completed", read)).toBe(true);
    expect(await turnOver(() => "in_progress", read)).toBe(false);
  });

  it("asks the server where nothing was heard, the row held here being old", async () => {
    expect(await turnOver(() => undefined, async () => ({ status: "in_progress" }))).toBe(false);
    expect(await turnOver(() => undefined, async () => ({ status: "completed" }))).toBe(true);
    expect(await turnOver(() => undefined, () => Promise.reject(new Error("down")))).toBe(false);
  });

  it("lets a word heard during the read win over it", async () => {
    let heard: "in_progress" | undefined;
    const read = async () => {
      heard = "in_progress";
      return { status: "completed" as const };
    };
    expect(await turnOver(() => heard, read)).toBe(false);
  });
});

describe("missedEvents", () => {
  it("answers what follows the newest held event, in log order", () => {
    const held = [ev("a", 1), ev("b", 2)];
    const tail = [ev("a", 1), ev("b", 2), ev("c", 3), ev("d", 4)];
    expect(missedEvents(held, tail)!.map((e) => e.id)).toEqual(["c", "d"]);
  });

  it("follows log position, not seq, since a subagent restarts at 0", () => {
    const held = [ev("main", 40), ev("sub", 0)];
    const tail = [ev("main", 40), ev("sub", 0), ev("sub2", 1), ev("main2", 41)];
    expect(missedEvents(held, tail)!.map((e) => e.id)).toEqual(["sub2", "main2"]);
  });

  it("asks for an older page when the tail shares nothing", () => {
    expect(missedEvents([ev("a", 1)], [ev("x", 9)])).toBeNull();
  });

  it("answers nothing new when the client is current", () => {
    expect(missedEvents([ev("a", 1)], [ev("a", 1)])).toEqual([]);
  });
});
