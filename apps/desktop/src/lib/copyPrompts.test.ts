import { describe, expect, it } from "vitest";

import { COPY_PROMPTS } from "@/lib/copyPrompts";

describe("COPY_PROMPTS", () => {
  it("each says what to do and points at a docs page, with no steps of its own", () => {
    for (const prompt of COPY_PROMPTS) {
      expect(prompt).toMatch(/Follow the guide at https:\/\/www\.drayhq\.com\/docs\/[a-z-/]+(#[a-z-]+)?\.$/);
      expect(prompt).not.toContain("\n");
      expect(prompt.split(". ").length).toBeLessThanOrEqual(2);
    }
  });
});
