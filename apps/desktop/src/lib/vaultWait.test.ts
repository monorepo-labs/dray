import { describe, expect, it } from "vitest";

import { tooManyTries, waitLeft, waitSaid } from "@/lib/vaultWait";

describe("a wait after too many passphrases", () => {
  const wait = { ms: 60_000, wall: 1_000_000, steady: 500 };

  it("counts down and stops at nothing", () => {
    expect(waitLeft(wait, 1_010_000, 10_500)).toBe(50_000);
    expect(waitLeft(wait, 1_090_000, 90_500)).toBe(0);
  });

  it("outlasts neither a clock set back nor a sleep the steady one missed", () => {
    expect(waitLeft(wait, 0, 60_500)).toBe(0);
    expect(waitLeft(wait, 1_060_000, 700)).toBe(0);
  });

  it("says minutes, then seconds, rounded up", () => {
    expect(tooManyTries(240_000)).toBe("Too many tries. Try again in 4 min.");
    expect(tooManyTries(180_001)).toBe("Too many tries. Try again in 4 min.");
    expect(tooManyTries(60_000)).toBe("Too many tries. Try again in 1 min.");
    expect(tooManyTries(58_200)).toBe("Too many tries. Try again in 59 sec.");
  });

  it("reads the wait back out of the server's words", () => {
    expect(waitSaid(tooManyTries(240_000))).toBe(240_000);
    expect(waitSaid(`Error: ${tooManyTries(45_000)}`)).toBe(45_000);
    expect(waitSaid("wrong passphrase")).toBeNull();
  });
});
