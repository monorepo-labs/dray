import { describe, expect, it } from "vitest";

import { carryOffset } from "@/lib/keepSelection";

describe("a selection carried onto a message drawn again", () => {
  it("keeps its place as the reply grows", () => {
    expect(carryOffset("Hello wor", 5, "Hello world, and more")).toBe(5);
    expect(carryOffset("Hello wor", 9, "Hello world, and more")).toBe(9);
  });

  it("allows for text ahead of the committed copy", () => {
    expect(carryOffset("Hello", 5, "You: Hello")).toBe(10);
  });

  it("takes the start and gives up on text that is gone", () => {
    expect(carryOffset("Hello", 0, "Anything")).toBe(0);
    expect(carryOffset("Hello", 3, "Goodbye")).toBeNull();
  });
});
