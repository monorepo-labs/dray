import { describe, expect, it } from "vitest";

import { installCount } from "@/lib/pluginMarket";

describe("installCount", () => {
  it("says nothing for none, or for a count nobody read", () => {
    expect([0, null, undefined].map(installCount)).toEqual([null, null, null]);
  });

  it("shortens a long one", () => {
    expect([1, 640, 1240].map(installCount)).toEqual(["1", "640", "1.2K"]);
  });
});
