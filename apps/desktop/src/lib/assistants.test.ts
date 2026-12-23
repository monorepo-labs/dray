import { describe, expect, it } from "vitest";

import { markOf, reachSaid, serverLabel, usedSaid } from "@/lib/assistants";

const servers = [
  { id: "a", name: "Mac", org: "Home" },
  { id: "b", name: "Mac", org: "Work" },
  { id: "c", name: "Box", org: "Work" },
];

describe("assistants", () => {
  it("wears only its own maker's mark", () => {
    expect(["Claude Code", "ChatGPT", "codex", "Grok", "Cursor", "Not Claude"].map(markOf)).toEqual([
      "claude_code",
      "codex",
      "codex",
      "grok",
      null,
      null,
    ]);
  });

  it("counts only the ticks the list can show", () => {
    expect(reachSaid("any", servers)).toBe("Any server");
    expect(reachSaid(["a"], servers)).toBe("1 server");
    expect(reachSaid(["a", "c", "gone"], servers)).toBe("2 servers");
    expect(reachSaid(["gone"], servers)).toBe("No servers");
  });

  it("names the org where two servers share a name", () => {
    expect(servers.map((s) => serverLabel(s, servers))).toEqual(["Mac · Home", "Mac · Work", "Box"]);
  });

  it("says when it was used, and read only first", () => {
    const ago = (ms: number) => new Date(Date.now() - ms).toISOString();
    expect(usedSaid({ access: "full", usedAt: ago(0) })).toBe("Used just now");
    expect(usedSaid({ access: "read", usedAt: ago(3 * 86_400_000) })).toBe("Read only · Used 3d ago");
    expect(usedSaid({ access: "full", usedAt: "2020-05-04T12:00:00Z" })).toMatch(/^Used \D+/);
  });
});
