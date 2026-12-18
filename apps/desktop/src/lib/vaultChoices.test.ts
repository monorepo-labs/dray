import { describe, expect, it } from "vitest";

import type { SecretTask } from "@/types/events";

import { vaultChoices } from "./vaultChoices";

const task = (over: Partial<SecretTask> = {}): SecretTask => ({
  sessionId: "t",
  title: "Task",
  machine: "box-2",
  machineId: "m2",
  requestId: "r",
  keeps: true,
  ...over,
});

describe("vaultChoices", () => {
  it("keeps a task's own card on its machine", () => {
    expect(vaultChoices("box-1")).toEqual([{ place: "card", label: "box-1" }]);
  });

  it("offers a bot's machine first, then its task's, and nothing more", () => {
    expect(vaultChoices("bot-box", task())).toEqual([
      { place: "card", label: "bot-box" },
      { place: "task", label: "box-2" },
    ]);
  });

  it("offers no save on a task's server that can't keep one", () => {
    expect(vaultChoices("bot-box", task({ keeps: false }))).toEqual([{ place: "card", label: "bot-box" }]);
  });
});
