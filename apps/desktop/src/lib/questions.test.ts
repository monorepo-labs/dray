import { describe, expect, it } from "vitest";

import { cardQuestions } from "@/lib/questions";
import type { OpenQuestion } from "@/types/events";

const q = (id: string, askedAt: string, requestId: string | null = null): OpenQuestion => ({
  id,
  sessionId: "s",
  text: id,
  context: null,
  eventId: null,
  requestId,
  source: requestId ? "tool" : "filed",
  askedAt,
});

describe("cardQuestions", () => {
  it("puts the newest first", () => {
    const shown = cardQuestions([q("old", "2026-12-09T08:00:00Z"), q("new", "2026-12-09T09:00:00Z")], false);
    expect(shown.map((s) => s.id)).toEqual(["new", "old"]);
  });

  it("leaves a tool's questions to its card while the session is behind one", () => {
    const held = [q("filed", "2026-12-09T08:00:00Z"), q("tool", "2026-12-09T09:00:00Z", "req")];
    expect(cardQuestions(held, true).map((s) => s.id)).toEqual(["filed"]);
    expect(cardQuestions(held, false).map((s) => s.id)).toEqual(["tool", "filed"]);
  });
});
