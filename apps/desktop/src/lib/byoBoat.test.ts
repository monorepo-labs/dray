import { describe, expect, it } from "vitest";
import { signedInDetail } from "./byoBoat";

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
