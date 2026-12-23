import { expect, it, vi } from "vitest";

import type { Assistants } from "@/lib/assistants";

// No DOM here, so the hook runs once and its state is read off the setters.
const state: unknown[] = [];
vi.mock("react", () => ({
  useCallback: <T>(run: T) => run,
  useEffect: (run: () => void) => run(),
  useRef: <T>(current: T) => ({ current }),
  useState: (first: unknown) => {
    const at = state.push(first) - 1;
    return [first, (next: unknown) => (state[at] = typeof next === "function" ? next(state[at]) : next)];
  },
}));

const reads: ((all: Assistants) => void)[] = [];
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  invoke: (cmd: string) => (cmd === "mcp_assistants" ? new Promise((done) => reads.push(done)) : Promise.resolve()),
}));

import { useAssistants } from "./useAssistants";

const holding = (servers: string[]) => ({ assistants: [{ id: "a", servers }] }) as unknown as Assistants;
const settle = () => new Promise((done) => setTimeout(done));

it("keeps a saved tick when a read sent before it lands after", async () => {
  let focus = () => {};
  vi.stubGlobal("window", { addEventListener: (_: string, run: () => void) => (focus = run), removeEventListener: () => {} });
  const { setServers } = useAssistants("me");
  reads[0](holding(["mac"]));
  await settle();

  focus();
  setServers("a", ["mac", "box"] as never);
  await settle();
  expect(reads).toHaveLength(3);
  reads[2](holding(["mac", "box"]));
  await settle();
  reads[1](holding(["mac"]));
  await settle();
  expect(state[0]).toEqual(holding(["mac", "box"]));
});
