import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/transport", () => ({ invoke: vi.fn(), LOCAL: "local" }));

import { onboardingFailure } from "./analytics";

describe("onboardingFailure", () => {
  it("names each sentinel and phrase the installers answer with, and nothing else", () => {
    expect(onboardingFailure("no-brew")).toBe("no_installer");
    expect(onboardingFailure("no-installer")).toBe("no_installer");
    expect(onboardingFailure("no-privilege")).toBe("no_privilege");
    expect(onboardingFailure("cancelled")).toBe("cancelled");
    expect(onboardingFailure("Codex install took too long")).toBe("timed_out");
    expect(onboardingFailure("pi installed, but Dray can't find it")).toBe("not_found");
    expect(onboardingFailure("fx runs on macOS and Linux only")).toBe("unsupported");
    expect(onboardingFailure(new Error("E: Unable to locate package gh at /home/me"))).toBe("error");
  });
});
