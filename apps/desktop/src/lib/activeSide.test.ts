import { describe, expect, it } from "vitest";

import { everyRow, withChanged, withoutTask } from "@/lib/activeSide";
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

  it("finds rows of both sides, each once, and is the shown list when that is the active one", () => {
    const settled = [task("old", { archived: true }), task("a", { archived: true })];
    expect(everyRow(settled, rows).map((r) => [r.sessionId, r.archived])).toEqual([["old", true], ["a", true], ["chat", false]]);
    expect(everyRow(rows, rows)).toBe(rows);
  });
});
