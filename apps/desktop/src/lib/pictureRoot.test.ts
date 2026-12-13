import { describe, expect, it } from "vitest";

import { gap, shiftFor } from "@/lib/pictureRoot";

describe("gap", () => {
  const view = { top: 100, bottom: 900 };

  it("is 0 for a box overlapping the view, edges included", () => {
    expect(gap({ top: 50, bottom: 150 }, view)).toBe(0);
    expect(gap({ top: 900, bottom: 1200 }, view)).toBe(0);
  });

  it("measures from the nearer edge above and below", () => {
    expect(gap({ top: -400, bottom: -100 }, view)).toBe(200);
    expect(gap({ top: 1300, bottom: 1600 }, view)).toBe(400);
  });
});

describe("shiftFor", () => {
  it("moves the view by what a picture above it gained or lost", () => {
    expect(shiftFor(0, 288, -500, 100)).toBe(288);
    expect(shiftFor(288, 180, -500, 100)).toBe(-108);
  });

  it("moves by the change for a picture straddling the top, keeping what is below it still", () => {
    expect(shiftFor(0, 288, 50, 100)).toBe(288);
  });

  it("leaves the view alone for a picture in it or below it", () => {
    expect(shiftFor(0, 288, 100, 100)).toBe(0);
    expect(shiftFor(0, 288, 1500, 100)).toBe(0);
  });
});
