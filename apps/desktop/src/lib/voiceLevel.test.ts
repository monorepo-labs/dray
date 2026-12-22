import { describe, expect, it } from "vitest";

import { voiceLevel } from "./voiceLevel";

describe("voiceLevel", () => {
  it("reads silence and room noise as nothing", () => {
    expect(voiceLevel(0)).toBe(0);
    expect(voiceLevel(Number.NaN)).toBe(0);
    expect(voiceLevel(0.003)).toBe(0);
  });

  it("lifts a quiet mic's speech well off the floor", () => {
    // -26 dBFS, a soft voice into a laptop mic: linear ×1.6 drew it at 0.08.
    expect(voiceLevel(0.05)).toBeGreaterThan(0.6);
    // -40 dBFS, a mumble, still reads as something.
    expect(voiceLevel(0.01)).toBeGreaterThan(0.25);
  });

  it("pins loud speech and clips nothing past full", () => {
    expect(voiceLevel(0.2)).toBe(1);
    expect(voiceLevel(1)).toBe(1);
    expect(voiceLevel(4)).toBe(1);
  });

  it("rises with the peak", () => {
    const xs = [0.004, 0.008, 0.02, 0.05, 0.1].map(voiceLevel);
    for (let i = 1; i < xs.length; i++) expect(xs[i]).toBeGreaterThan(xs[i - 1]);
  });
});
