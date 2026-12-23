import { afterEach, describe, expect, it, vi } from "vitest";
import {
  autoLabel,
  autoToLocal,
  autoToUtc,
  boatPicked,
  agentsBehind,
  offersHomeAgents,
  drayBehind,
  isSandboxId,
  providerOf,
  refreshSandboxes,
  sandboxLabel,
  sandboxNames,
  sandboxPicked,
  setSandboxPick,
  signedInDetail,
  type ConnectedSandbox,
} from "./byoBoat";

const asked: ((ids: string[]) => void)[] = [];
vi.mock("@/lib/transport", async (original) => ({
  ...(await original<typeof import("@/lib/transport")>()),
  invoke: (cmd: string) => {
    if (cmd !== "sandbox_accounts") return Promise.resolve([]);
    return new Promise((resolve) =>
      asked.push((ids) => resolve(ids.map((id) => ({ id, provider: id, account: { connected: true, login: id, org: null, error: null } })))),
    );
  },
}));

describe("refreshSandboxes", () => {
  it("asks again for a caller arriving while an older read runs", async () => {
    const before = refreshSandboxes();
    await vi.waitFor(() => expect(asked).toHaveLength(1));
    // A key added now is not in the answer already on its way.
    const after = [refreshSandboxes(), refreshSandboxes()];
    asked[0]([]);
    expect(await before).toEqual([]);
    await vi.waitFor(() => expect(asked).toHaveLength(2));
    asked[1](["instabox"]);
    for (const found of await Promise.all(after)) expect(found.map((s) => s.id)).toEqual(["instabox"]);
    expect(asked).toHaveLength(2);
  });
});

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

describe("agentsBehind", () => {
  it("follows the server's last check, and reads an older server's base as current", () => {
    expect(agentsBehind({ agents: { on: { codex: "0.170.0" }, behind: ["codex"] } })).toBe(true);
    expect(agentsBehind({ agents: { on: { codex: "0.170.0" }, behind: [] } })).toBe(false);
    expect(agentsBehind({ agents: null })).toBe(false);
    expect(agentsBehind({} as Parameters<typeof agentsBehind>[0])).toBe(false);
  });
});

describe("offersHomeAgents", () => {
  const home = { dray: null, exists: true, updating: false, error: null };
  it("offers one never read, which the switch off would leave unread for good", () => {
    expect(offersHomeAgents({ ...home, agents: null })).toBe(true);
    expect(offersHomeAgents({ ...home, agents: { on: {}, behind: ["codex"] } })).toBe(true);
    expect(offersHomeAgents({ ...home, agents: { on: { codex: "0.179.0" }, behind: [] } })).toBe(false);
  });
  it("offers nothing where there is none, one is updating, or the server is older", () => {
    expect(offersHomeAgents({ ...home, exists: false, agents: null })).toBe(false);
    expect(offersHomeAgents({ ...home, updating: true, agents: null })).toBe(false);
    expect(offersHomeAgents(home as unknown as Parameters<typeof offersHomeAgents>[0])).toBe(false);
    expect(offersHomeAgents(null)).toBe(false);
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

  it("keeps a second account's pick apart from Boat's first", () => {
    setSandboxPick("q", "boat-1a2b3c4d");
    expect(sandboxPicked("q")).toBe("boat-1a2b3c4d");
    expect(boatPicked("q")).toBe(false);
    setSandboxPick("q", null);
  });
});

describe("sandbox accounts", () => {
  const acct = (id: string, org: string | null, login: string | null = null): ConnectedSandbox => ({
    id,
    provider: providerOf(id),
    account: { connected: true, login, org, error: null },
    key: "local",
  });

  it("reads ids, the first spelled as its provider", () => {
    expect(isSandboxId("boat")).toBe(true);
    expect(isSandboxId("boat-1a2b3c4d")).toBe(true);
    expect(isSandboxId("boat-1A2B3C4D")).toBe(false);
    expect(isSandboxId("cubicle")).toBe(true);
    expect(isSandboxId("cubicle-0000beef")).toBe(true);
    expect(isSandboxId("cloud")).toBe(false);
    expect(isSandboxId("my-box")).toBe(false);
    expect(providerOf("agent37-0000beef")).toBe("agent37");
    expect(providerOf("cubicle-0000beef")).toBe("cubicle");
  });

  it("names each by its org, else login, else provider, numbering a repeat", () => {
    const all = [acct("boat", "Dray"), acct("boat-1a2b3c4d", "Dray"), acct("boat-0000beef", null, "me@x.dev"), acct("e2b", null)];
    expect(sandboxNames(all)).toEqual({ boat: "Dray", "boat-1a2b3c4d": "Dray 2", "boat-0000beef": "me@x.dev", e2b: "E2B" });
  });

  it("names the account in the composer only where two share a provider", () => {
    const all = [acct("boat", "Dray"), acct("boat-1a2b3c4d", "Acme"), acct("instabox", "Dray")];
    expect(sandboxLabel("boat-1a2b3c4d", all)).toBe("Boat · Acme");
    expect(sandboxLabel("boat", all)).toBe("Boat · Dray");
    expect(sandboxLabel("instabox", all)).toBe("Instabox");
  });
});
