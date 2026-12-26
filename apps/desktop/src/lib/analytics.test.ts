import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/transport", () => ({ invoke: vi.fn(), LOCAL: "local" }));

import { invoke } from "@/lib/transport";

import { failureOf, NoBrowser, onboardingFailure, trackOnboarding } from "./analytics";

describe("trackOnboarding", () => {
  it("reports a failure pressed again once, and every distinct one", () => {
    const calls = vi.mocked(invoke);
    calls.mockResolvedValue(undefined);
    for (let i = 0; i < 29; i++) trackOnboarding("git_install", "failed", { reason: "no_installer" });
    trackOnboarding("git_install", "failed", { reason: "error" });
    trackOnboarding("agent_install", "failed", { harness: "pi", reason: "error" });
    trackOnboarding("agent_install", "failed", { harness: "codex", reason: "error" });
    // Told apart by the error, which is never sent.
    for (const err of ["disk full", "disk full", "offline"]) trackOnboarding("agent_install", "failed", { harness: "pi", reason: "error" }, err);
    trackOnboarding("git_install", "shown");
    trackOnboarding("git_install", "shown");
    expect(calls.mock.calls.map(([, args]) => args)).toEqual([
      { step: "git_install", outcome: "failed", detail: { reason: "no_installer" } },
      { step: "git_install", outcome: "failed", detail: { reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "pi", reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "codex", reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "pi", reason: "error" } },
      { step: "agent_install", outcome: "failed", detail: { harness: "pi", reason: "error" } },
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
    expect(onboardingFailure("pi needs Node.js, and installing it failed: could not download the Node.js installer: x")).toBe(
      "dependency_failed",
    );
    expect(onboardingFailure("could not look up the Node.js installer: error sending request")).toBe("download_failed");
    expect(onboardingFailure("the Git installer has no published checksum")).toBe("download_failed");
    expect(onboardingFailure("no Git installer for this PC")).toBe("no_installer");
    expect(onboardingFailure("Codex install failed")).toBe("installer_failed");
    expect(onboardingFailure("Codex install failed: the disk is full")).toBe("installer_failed");
    expect(onboardingFailure("pi needs Node.js, and installing it failed: the disk is full")).toBe("dependency_failed");
    expect(onboardingFailure(new Error("E: Unable to locate package gh at /home/me"))).toBe("error");
  });
});

describe("failureOf", () => {
  it("carries the closed reason alone, never the error's text", () => {
    expect(failureOf("Codex install stalled: nothing downloaded for 5 minutes")).toEqual({ reason: "stalled" });
    expect(failureOf(new NoBrowser("no application for https"))).toEqual({ reason: "no_browser" });
    expect(failureOf(new Error("cp: cannot create '/home/asha/.local/bin/agy'"))).toEqual({ reason: "error" });
  });
});
