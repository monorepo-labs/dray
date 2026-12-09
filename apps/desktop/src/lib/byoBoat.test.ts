import { describe, expect, it } from "vitest";
import { drayBehind, signedInDetail } from "./byoBoat";

describe("signedInDetail", () => {
  const at = "2026-12-07T10:00:00Z";

  it("reads plan and email as Paper has them", () => {
    expect(signedInDetail({ who: "a@b.dev", plan: "plus", at })).toBe("Plus · a@b.dev");
    expect(signedInDetail({ who: "a@b.dev", plan: "prolite", at })).toBe("Pro Lite · a@b.dev");
    expect(signedInDetail({ who: "a@b.dev", plan: "self_serve_business_prolite", at })).toBe(
      "Self serve business prolite · a@b.dev",
    );
  });

  it("falls back where the CLI named nobody", () => {
    expect(signedInDetail({ who: "octocat", plan: null, at })).toBe("octocat");
    expect(signedInDetail({ who: null, plan: null, at })).toBe("Signed in");
    expect(signedInDetail(null)).toBe("Not signed in");
  });
});

describe("drayBehind", () => {
  it("offers an update only below the newest release", () => {
    expect(drayBehind("0.26.0", "0.27.0")).toBe(true);
    expect(drayBehind("0.27.0", "0.27.0")).toBe(false);
    expect(drayBehind("0.28.0-beta.1", "0.27.0")).toBe(false);
  });

  it("takes a sandbox that never said its Dray for behind", () => {
    expect(drayBehind(null, "0.27.0")).toBe(true);
    expect(drayBehind(undefined, "0.27.0")).toBe(true);
  });

  it("offers nothing when the releases couldn't be read", () => {
    expect(drayBehind("0.1.0", null)).toBe(false);
  });
});
