import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn(async (..._args: unknown[]): Promise<unknown> => null);
vi.mock("@/lib/transport", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import { carryAgent, forksIntoWorktree } from "@/lib/acpAgents";

const omp = { id: "omp", label: "omp", command: "omp", args: ["acp"], env: {}, version: null, fromRegistry: false, icon: null };

/// Answers `acp_agents` per server from `lists`, and records adopts.
function servers(lists: Record<string, unknown[]>) {
  invoke.mockImplementation(async (...call: unknown[]) => {
    const [cmd, args, server] = call as [string, { agent?: unknown }, string];
    if (cmd === "acp_agents") return lists[server] ?? [];
    if (cmd === "acp_agent_adopt") return args.agent;
    throw new Error(`unexpected ${cmd}`);
  });
}

describe("forksIntoWorktree", () => {
  it("leaves out the agents whose fork the server refuses to move", () => {
    expect((["claude_code", "codex", "opencode", "acp:kiro"] as const).map(forksIntoWorktree)).toEqual([true, true, false, false]);
  });
});

describe("carryAgent", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("adopts an added agent the machine lacks, as the source holds it", async () => {
    servers({ local: [omp], box: [] });
    await carryAgent("acp:omp", "local", "box");
    expect(invoke).toHaveBeenCalledWith("acp_agent_adopt", { agent: omp }, "box");
  });

  it("leaves a machine that already has it", async () => {
    servers({ local: [omp], box: [omp] });
    await carryAgent("acp:omp", "local", "box");
    expect(invoke.mock.calls.some(([cmd]) => cmd === "acp_agent_adopt")).toBe(false);
  });

  it("refuses a machine whose agent of that id is another one", async () => {
    servers({ local: [omp], box: [{ ...omp, args: ["--acp"] }] });
    await expect(carryAgent("acp:omp", "local", "box")).rejects.toThrow(/another agent/);
  });

  it("takes the same command in another folder as the same agent", async () => {
    servers({ local: [{ ...omp, command: "/usr/local/bin/omp" }], box: [omp] });
    await carryAgent("acp:omp", "local", "box");
    expect(invoke.mock.calls.some(([cmd]) => cmd === "acp_agent_adopt")).toBe(false);
  });

  it("asks nothing for a built-in agent or the same server", async () => {
    await carryAgent("claude_code", "local", "box");
    await carryAgent("acp:omp", "local", "local");
    expect(invoke).not.toHaveBeenCalled();
  });
});
