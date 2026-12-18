import { describe, expect, it } from "vitest";

import { agentsIn, sessionsIn } from "@/lib/importSessions";
import type { ImportProject } from "@/types/events";

const projects: ImportProject[] = [
  { path: "/a", name: "a", attached: true, agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 2 }] },
  { path: "/b", name: "b", attached: false, agents: [{ harness: "pi", count: 1 }, { harness: "claude_code", count: 3 }] },
];

describe("import sessions", () => {
  it("counts only the picked projects' sessions", () => {
    expect(sessionsIn(projects, new Set(["/a", "/b"]))).toBe(26);
    expect(sessionsIn(projects, new Set(["/b"]))).toBe(4);
    expect(sessionsIn(projects, new Set())).toBe(0);
  });

  it("names each agent once, in first-seen order", () => {
    expect(agentsIn(projects)).toEqual(["claude_code", "codex", "pi"]);
  });
});
