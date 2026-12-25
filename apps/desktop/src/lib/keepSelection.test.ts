import { describe, expect, it } from "vitest";

import { carryOffset } from "@/lib/keepSelection";

describe("a selection carried onto a message drawn again", () => {
  it("keeps its place as the reply grows", () => {
    expect(carryOffset("Hello", "Hello world, and more")).toBe(5);
    expect(carryOffset("Hello wor", "Hello world, and more")).toBe(9);
  });

  it("allows for text ahead of the committed copy", () => {
    expect(carryOffset("Hello", "You: Hello")).toBe(10);
  });

  it("allows for space between blocks that one drawing has and the other has not", () => {
    expect(carryOffset("Plan\nWords first", "PlanWords first. More")).toBe(15);
    expect(carryOffset("PlanWords ", "\nPlan\n\nWords first")).toBe(13);
    expect(carryOffset("\n\n\nab", "\nabc")).toBe(3);
  });

  it("takes the start and gives up on text that is gone", () => {
    expect(carryOffset("", "Anything")).toBe(0);
    expect(carryOffset("Hel", "Goodbye")).toBeNull();
  });
});
