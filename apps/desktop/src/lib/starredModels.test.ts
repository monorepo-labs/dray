import { describe, expect, it, vi } from "vitest";

import {
  byProvider,
  defaultStars,
  matchesQuery,
  seedShortlist,
  seedKey,
  shortlist,
  starsFor,
  starsToAdd,
  toggleStar,
} from "./starredModels";
import type { Model, ModelId } from "@/types/events";

function model(id: string, over: Partial<Model> = {}): Model {
  const [provider, label] = id.split("/");
  return {
    id: id as ModelId,
    label: label ?? id,
    efforts: [],
    defaultEffort: null,
    arg: label ?? id,
    provider: provider ?? "",
    acceptsImages: true,
    secondary: false,
    supportsFast: false,
    ...over,
  };
}

const XAI = model("xai/grok-4.6");
const SPARK = model("openai-codex/gpt-5.3-codex-spark");
const SOL = model("openai-codex/gpt-5.6-sol");

describe("shortlist", () => {
  it("keeps the starred models in the list's own order", () => {
    const drawn = shortlist([XAI, SPARK, SOL], [SOL.id, XAI.id], "" as ModelId);

    expect(drawn.map((m) => m.id)).toEqual([XAI.id, SOL.id]);
  });

  /// A session already running on a model reads its own name off this list.
  /// Unstarring it mid-session would leave the trigger naming a model the menu
  /// says nothing about.
  it("draws the session's own model whether or not it is starred", () => {
    const drawn = shortlist([XAI, SPARK, SOL], [SOL.id], SPARK.id);

    expect(drawn.map((m) => m.id)).toEqual([SPARK.id, SOL.id]);
  });

  /// Logging a provider out is a state that ends. Dropping the star would make
  /// the reader set it up again on the way back.
  it("draws nothing for a star no provider currently serves", () => {
    const drawn = shortlist([XAI], ["xai/grok-4.6", "gone/model"] as ModelId[], "" as ModelId);

    expect(drawn.map((m) => m.id)).toEqual([XAI.id]);
  });

  it("draws nothing at all before anything is starred", () => {
    expect(shortlist([XAI, SPARK], [], "" as ModelId)).toEqual([]);
  });
});

describe("byProvider", () => {
  it("gathers each provider once, in the order the list arrived in", () => {
    const groups = byProvider([SPARK, XAI, SOL]);

    expect(groups.map((g) => g.provider)).toEqual(["openai-codex", "xai"]);
    expect(groups[0].models.map((m) => m.id)).toEqual([SPARK.id, SOL.id]);
  });
});

describe("toggleStar", () => {
  it("adds a missing star and removes a present one", () => {
    expect(toggleStar([], XAI.id)).toEqual([XAI.id]);
    expect(toggleStar([XAI.id, SOL.id], XAI.id)).toEqual([SOL.id]);
  });
});

describe("defaultStars", () => {
  /// One needle answers for both spellings: the gateway prefixes a model with
  /// its vendor where fx's own providers name it bare.
  it("matches a whole id and a last segment alike", () => {
    const gateway = [model("openai/gpt-5.6-sol"), model("spacexai/grok-4.6")];
    expect(defaultStars("fx", "gateway", gateway)).toEqual([
      "openai/gpt-5.6-sol",
      "spacexai/grok-4.6",
    ]);
    expect(defaultStars("fx", "grok", [model("grok-4.6")])).toEqual(["grok-4.6"]);
  });

  /// A needle naming nothing the provider serves seeds nothing, which is the
  /// state the picker was in before defaults existed.
  it("seeds only what the list holds", () => {
    expect(defaultStars("fx", "codex", [SPARK])).toEqual([]);
    expect(defaultStars("fx", "codex", [model("gpt-5.6-sol"), SPARK])).toEqual([
      "gpt-5.6-sol",
    ]);
    expect(defaultStars("fx", "nobody", [model("gpt-5.6-sol")])).toEqual([]);
  });

  /// The written lists seed what used to be their top level; `secondary` is
  /// what used to fold a row under "More models".
  it("stars a written list's non-secondary rows", () => {
    const claude = [model("fable"), model("opus"), model("haiku", { secondary: true })];
    expect(defaultStars("claude_code", "", claude)).toEqual(["fable", "opus"]);
    expect(defaultStars("codex", "", claude)).toEqual(["fable", "opus"]);
  });

  it("seeds nothing for pi", () => {
    expect(defaultStars("pi", "xai", [XAI])).toEqual([]);
  });
});

describe("starsToAdd", () => {
  const astra = model("gpt6_astra");
  const sol = model("gpt-6-sol");
  const luna = model("gpt-6-luna", { secondary: true });
  const newest = model("gpt-6.2-sol");
  const ids = (...xs: string[]) => xs as ModelId[];

  it("seeds a first landing and records every row it showed", () => {
    expect(starsToAdd("codex", "", [astra, sol, luna], [], undefined, false)).toEqual({
      add: ["gpt6_astra", "gpt-6-sol"],
      offered: ["gpt6_astra", "gpt-6-sol", "gpt-6-luna"],
    });
  });

  /// The bug this exists for: a model published after the seed.
  it("stars a top-level row the first time it is offered", () => {
    const was = ids("gpt6_astra", "gpt-6-sol", "gpt-6-luna");
    const next = starsToAdd("codex", "", [newest, astra, sol, luna], ids("gpt6_astra"), was, true);
    // 6 Sol was offered before and left unstarred, so it stays that way.
    expect(next.add).toEqual(["gpt-6.2-sol"]);
    expect(next.offered).toEqual([...was, "gpt-6.2-sol"]);
    expect(starsToAdd("codex", "", [newest, astra], [], next.offered, true).add).toEqual([]);
  });

  it("never stars a row that arrives under More", () => {
    expect(starsToAdd("codex", "", [astra, luna], [], ids("gpt6_astra"), true).add).toEqual([]);
  });

  /// Seeded before the record existed: only the harness's default is owed.
  it("stars the default alone on a shortlist with no record", () => {
    const next = starsToAdd("codex", "", [newest, astra, sol], ids("gpt6_astra"), undefined, true);
    expect(next.add).toEqual(["gpt-6.2-sol"]);
    expect(next.offered).toEqual(["gpt-6.2-sol", "gpt6_astra", "gpt-6-sol"]);
    expect(starsToAdd("codex", "", [astra, sol], [], undefined, true).add).toEqual([]);
  });

  it("stars nothing already starred, and nothing for pi", () => {
    expect(starsToAdd("codex", "", [astra], ids("gpt6_astra"), [], true).add).toEqual([]);
    expect(starsToAdd("pi", "xai", [XAI], [], [], true).add).toEqual([]);
  });
});

describe("starsFor", () => {
  /// grok and fx's grok provider both serve `grok-4.6`; a flat list made a
  /// star in one picker a star in the other.
  it("keeps each harness's stars apart", () => {
    const map = { grok: ["grok-4.6"], fx: ["grok-4.7"] } as never;
    expect(starsFor(map, "grok")).toEqual(["grok-4.6"]);
    expect(starsFor(map, "fx")).toEqual(["grok-4.7"]);
    expect(starsFor(map, "codex")).toEqual([]);
  });
});

describe("seedKey", () => {
  /// fx has providers named after the other harnesses, and a shared marker
  /// would let seeding one skip the other.
  it("keeps fx providers and harnesses apart", () => {
    expect(seedKey("fx", "codex")).toBe("codex");
    expect(seedKey("codex", "")).toBe("harness:codex");
  });
});

describe("matchesQuery", () => {
  it("matches nothing away when the query is blank", () => {
    expect(matchesQuery(XAI, "")).toBe(true);
    expect(matchesQuery(XAI, "   ")).toBe(true);
  });

  it("reads the label, the provider and the id", () => {
    expect(matchesQuery(SOL, "SOL")).toBe(true);
    expect(matchesQuery(SOL, "openai")).toBe(true);
    expect(matchesQuery(SOL, "openai-codex/gpt-5.6")).toBe(true);
    expect(matchesQuery(SOL, "grok")).toBe(false);
  });
});

describe("seedShortlist", () => {
  it("seeds and records the stars once, as the composer's picker does", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
      removeItem: (k: string) => void store.delete(k),
    });
    const list = [model("anthropic/opus"), model("anthropic/haiku", { secondary: true })];
    expect(seedShortlist("claude_code", list)).toEqual(["anthropic/opus"]);
    expect(JSON.parse(store.get("ade.fxStarsSeeded")!)).toEqual(["harness:claude_code"]);
    // A second landing adds nothing: unstarring after the seed must stick.
    store.set("ade.starredModelsByHarness", JSON.stringify({ claude_code: [] }));
    expect(seedShortlist("claude_code", list)).toEqual([]);
    vi.unstubAllGlobals();
  });
});
