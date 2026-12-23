import { expect, test } from "vitest";

import atlas from "./atlas.json";
import { fit, SEAM, WIDE } from "./fit";

/// The furthest the ground slides with the cursor, as `World` has it.
const SLIDE = 29;

test("both halves have ground where they meet, at any width and any slide", () => {
  const end = ([, , w, , x]: number[]) => x + w / atlas.px;
  const left = end(atlas.parts["ground.left"]);
  const right = atlas.parts["ground.right"][4];
  for (let w = 300; w <= 4000; w++) {
    const { k, x } = fit(w);
    expect(x + SEAM / 2, `left half, ${w} wide`).toBeLessThanOrEqual((left - SLIDE) * k + 0.5);
    expect(x - SEAM / 2, `right half, ${w} wide`).toBeGreaterThanOrEqual(w - (WIDE - right - SLIDE) * k - 0.5);
  }
});
