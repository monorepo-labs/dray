import { describe, expect, it } from "vitest";

import { baseFixPrompt } from "./baseFix";

describe("baseFixPrompt", () => {
  const fix = {
    repo: "acme/app",
    app: { name: "core", path: "crates/core", build: "cargo build --manifest-path crates/core/Cargo.toml" },
    error: "  error: linking with `cc` failed\n",
    machine: null,
  };

  it("carries the app, its build and the error, and names the commands that mend the base", () => {
    const prompt = baseFixPrompt(fix);
    expect(prompt).toContain("core (crates/core) failed to build in the Boat sandbox base for acme/app.");
    expect(prompt).toContain("`cargo build --manifest-path crates/core/Cargo.toml`");
    expect(prompt).toContain("```\nerror: linking with `cc` failed\n```");
    expect(prompt).toContain("`dray sandbox base set acme/app …`");
    expect(prompt).toContain("`dray sandbox base build acme/app --no-wait`");
    expect(prompt).not.toContain("base log");
  });

  it("names the full log where the server kept one", () => {
    expect(baseFixPrompt({ ...fix, log: true })).toContain("`dray sandbox base log acme/app --app crates/core`");
  });

  it("points every command at the machine holding the base", () => {
    const prompt = baseFixPrompt({ ...fix, machine: "build box" });
    expect(prompt).toContain('`dray sandbox --machine "build box" base set acme/app …`');
    expect(prompt).not.toMatch(/`dray sandbox base/);
  });
});
