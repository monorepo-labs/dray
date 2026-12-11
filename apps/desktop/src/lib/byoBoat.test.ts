import { afterEach, describe, expect, it } from "vitest";
import { autoLabel, autoToLocal, autoToUtc, boatPicked, drayBehind, sandboxPicked, setSandboxPick, signedInDetail } from "./byoBoat";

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

describe("auto rebuild schedule", () => {
  const zone = process.env.TZ;
  afterEach(() => {
    process.env.TZ = zone;
  });
  // A Wednesday.
  const now = new Date("2026-12-09T12:00:00Z");

  it("sends a Kathmandu Monday 03:00 as Sunday 21:15 UTC and reads it back", () => {
    process.env.TZ = "Asia/Kathmandu";
    const local = { every: "weekly" as const, day: 0, minute: 3 * 60 };
    const utc = autoToUtc(local, now);
    expect(utc).toEqual({ every: "weekly", day: 6, minute: 21 * 60 + 15 });
    expect(autoToLocal(utc, now)).toEqual(local);
  });

  it("keeps a daily time across zones", () => {
    process.env.TZ = "America/Los_Angeles";
    const local = { every: "daily" as const, day: 0, minute: 22 * 60 };
    expect(autoToLocal(autoToUtc(local, now), now).minute).toBe(22 * 60);
  });

  it("says a schedule the way a row does", () => {
    expect(autoLabel({ every: "daily", day: 2, minute: 3 * 60 })).toBe("Daily 03:00");
    expect(autoLabel({ every: "weekly", day: 0, minute: 21 * 60 + 15 })).toBe("Mon 21:15");
  });
});

describe("sandbox picks", () => {
  it("keeps one provider per project, Boat's where older apps read it", () => {
    setSandboxPick("p", "instabox");
    expect(sandboxPicked("p")).toBe("instabox");
    expect(boatPicked("p")).toBe(false);
    setSandboxPick("p", "boat");
    expect(sandboxPicked("p")).toBe("boat");
    expect(boatPicked("p")).toBe(true);
    setSandboxPick("p", "e2b");
    expect(boatPicked("p")).toBe(false);
    expect(sandboxPicked("p")).toBe("e2b");
    setSandboxPick("p", null);
    expect(sandboxPicked("p")).toBeNull();
  });
});
