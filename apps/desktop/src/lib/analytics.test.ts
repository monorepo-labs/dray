import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/transport", () => ({ invoke: vi.fn(), LOCAL: "local" }));

import { invoke } from "@/lib/transport";

import { failureOf, onboardingFailure, trackOnboarding } from "./analytics";

describe("trackOnboarding", () => {
  it("reports a failure pressed again once, and every distinct one", () => {
    const calls = vi.mocked(invoke);
    calls.mockResolvedValue(undefined);
    for (let i = 0; i < 29; i++) trackOnboarding("git_install", "failed", { reason: "no_installer" });
    trackOnboarding("git_install", "failed", { reason: "error" });
    trackOnboarding("agent_install", "failed", { harness: "pi", reason: "error" });
    trackOnboarding("agent_install", "failed", { harness: "codex", reason: "error" });
    trackOnboarding("git_install", "shown");
    trackOnboarding("git_install", "shown");
    expect(calls.mock.calls.map(([, args]) => args)).toEqual([
      { step: "git_install", outcome: "failed", detail: { reason: "no_installer" } },
      { step: "git_install", outcome: "failed", detail: { reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "pi", reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "codex", reason: "error" } },
      { step: "git_install", outcome: "shown", detail: null },
      { step: "git_install", outcome: "shown", detail: null },
    ]);
  });
});

describe("onboardingFailure", () => {
  it("names each sentinel and phrase the installers answer with, and nothing else", () => {
    expect(onboardingFailure("no-brew")).toBe("no_installer");
    expect(onboardingFailure("no-installer")).toBe("no_installer");
    expect(onboardingFailure("no-privilege")).toBe("no_privilege");
    expect(onboardingFailure("cancelled")).toBe("cancelled");
    expect(onboardingFailure("Codex install took too long (45 minutes)")).toBe("timed_out");
    expect(onboardingFailure("Codex install stalled: nothing downloaded for 5 minutes")).toBe("stalled");
    expect(onboardingFailure("pi installed, but Dray can't find it")).toBe("not_found");
    expect(onboardingFailure("fx runs on macOS and Linux only")).toBe("unsupported");
    expect(onboardingFailure(new Error("E: Unable to locate package gh at /home/me"))).toBe("error");
  });
});

describe("failureOf", () => {
  it("carries the error's own text beside its reason, for the server to scrub", () => {
    expect(failureOf("Codex install stalled: nothing downloaded for 5 minutes")).toEqual({
      reason: "stalled",
      error: "Codex install stalled: nothing downloaded for 5 minutes",
    });
    expect(failureOf(new Error("boom"))).toEqual({ reason: "error", error: "Error: boom" });
  });
});
