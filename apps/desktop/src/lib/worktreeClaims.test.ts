import { describe, expect, it } from "vitest";

import { worktreeClaims } from "@/lib/worktreeClaims";

describe("worktree removal claims", () => {
  it("refuses a second press while the first is under way", () => {
    const claims = worktreeClaims<object>();
    expect(claims.claim("a", {})).toBe(true);
    expect(claims.claim("a", {})).toBe(false);
    expect(claims.claim("b", {})).toBe(true);
  });

  it("refuses the row the removal landed on, until a newer one replaces it", () => {
    const claims = worktreeClaims<object>();
    const row = {};
    claims.claim("a", row);
    claims.land("a", row);
    expect(claims.claim("a", row)).toBe(false);
    expect(claims.claim("a", {})).toBe(true);
  });

  it("allows a task restored after it landed with no row", () => {
    const claims = worktreeClaims<object>();
    claims.claim("a", undefined);
    claims.land("a", undefined);
    expect(claims.claim("a", undefined)).toBe(false);
    expect(claims.claim("a", {})).toBe(true);
  });

  it("allows another go after a refusal", () => {
    const claims = worktreeClaims<object>();
    claims.claim("a", undefined);
    claims.release("a");
    expect(claims.claim("a", undefined)).toBe(true);
  });
});
