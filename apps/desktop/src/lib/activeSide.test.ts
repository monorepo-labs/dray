import { describe, expect, it } from "vitest";

import { withChanged, withoutTask, withStatus, withTitle } from "@/lib/activeSide";
import { crewRows } from "@/lib/crew";
import type { SessionIndexItem } from "@/types/events";

const task = (sessionId: string, over: Partial<SessionIndexItem> = {}) =>
  ({ sessionId, title: sessionId, titleLocked: false, archived: false, created: "2026-12-01T10:00:00Z", modified: "2026-12-01T10:00:00Z", ...over }) as SessionIndexItem;

const rows = [task("chat"), task("a", { parentSessionId: "chat" })];
const ids = (list: SessionIndexItem[]) => list.map((r) => r.sessionId);

describe("the active side kept under the settled view", () => {
  it("still holds a bot's tasks as the bot starts and settles them", () => {
    const live = { statusBySession: {}, askingSessions: new Set<string>() };
    const crew = (list: SessionIndexItem[]) => crewRows(list, "chat", live).map((r) => r.item.sessionId).sort();
    const started = withChanged(rows, task("b", { parentSessionId: "chat" }));
    expect(crew(started)).toEqual(["a", "b"]);
    expect(crew(withChanged(started, task("a", { parentSessionId: "chat", archived: true })))).toEqual(["b"]);
  });

  it("takes a task unsettled from the list on screen", () => {
    expect(ids(withChanged(rows, task("back")))).toEqual(["chat", "a", "back"]);
  });

  it("drops a deleted task, and is the same list where it held none", () => {
    expect(ids(withoutTask(rows, "a"))).toEqual(["chat"]);
    expect(withoutTask(rows, "gone")).toBe(rows);
    expect(withChanged(rows, task("gone", { archived: true }))).toBe(rows);
  });

  it("follows when a turn last ended", () => {
    const at = "2026-12-01T11:00:00Z";
    expect(withStatus(rows, { sessionId: "a", status: "completed", modified: at })[1].modified).toBe(at);
    expect(withStatus(rows, { sessionId: "a", status: "in_progress", modified: null })).toBe(rows);
  });

  it("keeps a reader's rename over a generated title", () => {
    const renamed = withTitle(rows, { sessionId: "a", title: "Mine", titleLocked: true });
    expect(renamed[1].title).toBe("Mine");
    expect(withTitle(renamed, { sessionId: "a", title: "Made up", titleLocked: false })).toBe(renamed);
  });
});
