import { describe, expect, it } from "vitest";

import { matchSecrets, nearness, splitLikely } from "./secretPicker";

const NAMES = ["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "GH_TOKEN"];

describe("matchSecrets", () => {
  it("keeps everything for an empty search", () => {
    expect(matchSecrets(NAMES, "  ")).toEqual(NAMES);
  });

  it("matches part of a name, case aside", () => {
    expect(matchSecrets(NAMES, "npm")).toEqual(["NPM_TOKEN"]);
    expect(matchSecrets(NAMES, "Api")).toEqual(["OPENAI_API_KEY"]);
  });

  it("reads _ and spaces alike and wants every word", () => {
    expect(matchSecrets(NAMES, "github token")).toEqual(["GITHUB_TOKEN"]);
    expect(matchSecrets(NAMES, "gh_tok")).toEqual(["GH_TOKEN"]);
    expect(matchSecrets(NAMES, "token")).toEqual(["GITHUB_TOKEN", "NPM_TOKEN", "GH_TOKEN"]);
  });

  it("answers nothing when nothing matches", () => {
    expect(matchSecrets(NAMES, "stripe")).toEqual([]);
  });
});

describe("splitLikely", () => {
  const SAVED = ["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "RESEND_API_KEY", "VERCEL_AI_GATEWAY", "VERCEL_AI_GATEWAY_URL", "VERCEL_TOKEN"];
  const rows = SAVED.map((name) => ({ name }));

  it("puts names sharing a word that says whose first, nearest first", () => {
    const { likely, rest } = splitLikely("MIRROR_AI_GATEWAY_KEY", rows);
    expect(likely.map((r) => r.name)).toEqual(["VERCEL_AI_GATEWAY", "VERCEL_AI_GATEWAY_URL"]);
    expect(rest.map((r) => r.name)).toEqual(["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "RESEND_API_KEY", "VERCEL_TOKEN"]);
  });

  it("never counts a kind word alone", () => {
    expect(nearness("CARGO_TOKEN", "NPM_TOKEN")).toBe(0);
    expect(nearness("GH_TOKEN", "GITHUB_TOKEN")).toBe(1);
  });

  it("keeps the card's own machine ahead on a tie", () => {
    const mixed = [{ name: "VERCEL_AI_GATEWAY", server: "vps" }, { name: "VERCEL_AI_GATEWAY", server: "local" }];
    expect(splitLikely("AI_GATEWAY_KEY", mixed).likely.map((r) => r.server)).toEqual(["vps", "local"]);
  });
});
