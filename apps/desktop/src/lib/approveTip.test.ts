import { describe, expect, it } from "vitest";

import { showsTip, tipTarget, TIP_LIMIT } from "@/lib/approveTip";
import { botItems } from "@/lib/botTranscript";
import type { AgentEvent, AgentEventPayload } from "@/types/events";

let seq = 0;
const ev = (payload: AgentEventPayload) => ({ id: `e${seq}`, seq: seq++, payload, subagent: null }) as unknown as AgentEvent;
const message = (text: string, from: object | null) =>
  ev({
    type: "user_message", text, images: [], issues: [], baseline: null, queued: false, from, cwd: null, kickoff: false,
  } as unknown as AgentEventPayload);
const user = (text: string) => message(text, null);
const report = (text: string, extra: object = {}) =>
  message(text, { sessionId: "t1", title: "Pricing page", machine: null, ...extra });
const said = (text: string) => ev({ type: "assistant_text", block: null, text } as AgentEventPayload);
const none = new Map<string, string>();

describe("tipTarget", () => {
  it("is the bot's last reply to a task's report", () => {
    const first = said("Pricing page is done.");
    const last = said("PR #12 is up, want me to merge?");
    expect(tipTarget(botItems([user("ship it"), report("done"), first, last]), none)).toBe(last.id);
  });

  it("is nothing once the reader has spoken since, or reacted to it", () => {
    const reply = said("PR is up.");
    expect(tipTarget(botItems([report("done"), reply, user("thanks")]), none)).toBeNull();
    expect(tipTarget(botItems([report("done"), reply]), new Map([[reply.id, "❤️"]]))).toBeNull();
  });

  it("is nothing for a reply to the reader alone", () => {
    expect(tipTarget(botItems([user("hi"), said("Hello")]), none)).toBeNull();
    expect(tipTarget(botItems([report("done")]), none)).toBeNull();
  });

  it("passes over a stall nudge, a routine's report and a report left unanswered", () => {
    const reply = said("PR is up.");
    const items = botItems([
      report("done"),
      reply,
      report("Stall nudge: this task has sat idle for 20m."),
      said("Waiting on your review."),
      report("Morning digest", { routine: true }),
      said("Nothing new."),
      report("pushed a fix"),
    ]);
    expect(tipTarget(items, none)).toBe(reply.id);
  });
});

describe("showsTip", () => {
  it("shows under at most three replies, each for good, and never once done", () => {
    const full = { shown: ["a", "b", "c"], done: false };
    expect(full.shown.length).toBe(TIP_LIMIT);
    expect(showsTip({ shown: ["a"], done: false }, "b", false)).toBe(true);
    expect(showsTip(full, "c", false)).toBe(true);
    expect(showsTip(full, "d", false)).toBe(false);
    expect(showsTip({ ...full, done: true }, "c", false)).toBe(false);
    expect(showsTip({ shown: [], done: false }, null, false)).toBe(false);
  });

  it("waits out a running turn before taking a new reply", () => {
    expect(showsTip({ shown: [], done: false }, "a", true)).toBe(false);
    expect(showsTip({ shown: ["a"], done: false }, "a", true)).toBe(true);
  });
});
