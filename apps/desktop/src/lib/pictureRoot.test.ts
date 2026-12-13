import { describe, expect, it } from "vitest";

import { gap, rowShift } from "@/lib/pictureRoot";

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

describe("rowShift", () => {
  const one = (top: number, before: number | null, after: number) => ({ top, before, after });

  it("moves the view by what a picture above it gained or lost", () => {
    expect(rowShift([one(-500, 0, 288)], 100)).toBe(288);
    expect(rowShift([one(-500, 288, 180)], 100)).toBe(-108);
  });

  it("moves by the change for a picture straddling the top, keeping what is below it still", () => {
    expect(rowShift([one(50, 0, 288)], 100)).toBe(288);
  });

  it("leaves the view alone for a picture in it or below it, or never measured", () => {
    expect(rowShift([one(100, 0, 288)], 100)).toBe(0);
    expect(rowShift([one(1500, 0, 288)], 100)).toBe(0);
    expect(rowShift([one(-500, null, 288)], 100)).toBe(0);
  });

  it("shifts by a row's growth once when three pictures in it resize together", () => {
    expect(rowShift([one(-500, 100, 200), one(-500, 100, 200), one(-500.5, 100, 200)], 100)).toBe(100);
  });

  it("shifts by nothing when a shorter picture grows inside a taller row", () => {
    expect(rowShift([one(-500, 50, 80), one(-500, 200, 200)], 100)).toBe(0);
  });

  it("adds separate rows", () => {
    expect(rowShift([one(-900, 100, 200), one(-500, 100, 150)], 100)).toBe(150);
  });
});
