import { describe, expect, it } from "vitest";

import { FIRST_DAY, inDays, LAST_DAY, untilTomorrow } from "@/lib/holiday";

const at = (y: number, month: number, day: number, h = 12, min = 0, s = 0) => new Date(y, month - 1, day, h, min, s);

describe("the holiday days", () => {
  it("run from Dec 24 through Jan 3", () => {
    expect(FIRST_DAY).toEqual({ month: 12, day: 24 });
    expect(LAST_DAY).toEqual({ month: 1, day: 3 });
  });

  it("include both ends to the second, local time", () => {
    expect(inDays(at(2026, 12, 23, 23, 59, 59))).toBe(false);
    expect(inDays(at(2026, 12, 24, 0, 0, 0))).toBe(true);
    expect(inDays(at(2027, 1, 3, 23, 59, 59))).toBe(true);
    expect(inDays(at(2027, 1, 4, 0, 0, 0))).toBe(false);
  });

  it("carry across the new year", () => {
    expect(inDays(at(2026, 12, 31, 23, 59, 59))).toBe(true);
    expect(inDays(at(2027, 1, 1, 0, 0, 0))).toBe(true);
  });

  it("leave the rest of the year alone", () => {
    for (let month = 2; month <= 11; month++) expect(inDays(at(2026, month, 24))).toBe(false);
    expect(inDays(at(2026, 1, 24))).toBe(false);
    expect(inDays(at(2026, 12, 3))).toBe(false);
  });

  it("also take a range inside one year", () => {
    const [first, last] = [{ month: 12, day: 24 }, { month: 12, day: 26 }];
    expect(inDays(at(2026, 12, 26), first, last)).toBe(true);
    expect(inDays(at(2026, 12, 27), first, last)).toBe(false);
    expect(inDays(at(2027, 1, 1), first, last)).toBe(false);
  });
});

it("counts down to the next local midnight", () => {
  expect(untilTomorrow(at(2026, 12, 23, 23, 59, 0))).toBe(60_000);
  expect(untilTomorrow(at(2026, 12, 31, 23, 59, 59))).toBe(1000);
});
