import { describe, expect, it } from "vitest";

import { GUIDE, needLine } from "@/lib/tailscale";

describe("GUIDE", () => {
  it("links every platform to Tailscale's own download page", () => {
    const urls = GUIDE.flatMap((step) => step.links ?? []).map((link) => link.url);
    expect(urls).toContain("https://tailscale.com/download/ios");
    expect(urls).toContain("https://tailscale.com/download/android");
    expect(urls.every((url) => url.startsWith("https://"))).toBe(true);
  });
});

describe("needLine", () => {
  it("names what an existing handler serves", () => {
    expect(needLine({ kind: "taken", target: "http://127.0.0.1:3000" })).toBe("Tailscale already serves http://127.0.0.1:3000");
    expect(needLine({ kind: "install", fix: false })).toBe("Tailscale isn't installed");
  });
});
