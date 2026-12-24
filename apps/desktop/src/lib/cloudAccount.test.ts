import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => null, convertFileSrc: (p: string) => p }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));

const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
});

const {
  orgForRepo,
  cloudOpen,
  chooseOrg,
  chosenOrg,
  claimingOrgs,
  hoursLeft,
  planLine,
  pageOrg,
  pickPageOrg,
  needsSetup,
  openCloudProject,
  takeCloudRoute,
  projectRows,
  parseDotenv,
  envToSave,
  typedOverSaved,
  withDetected,
  clock,
  usageBars,
  price,
} = await import("./cloudAccount");
import type { CloudOrg, CloudPlan } from "./cloudAccount";
import type { Project } from "@/types/events";

const PLAN: CloudPlan = {
  name: "Starter",
  priceCents: 2000,
  includedCents: 2000,
  centsPerHour: 10,
  periodStart: "2026-11-18T00:00:00Z",
  periodEnd: "2026-12-18T00:00:00Z",
  status: "active",
};

const org = (id: string, github: string[], over: Partial<CloudOrg> = {}): CloudOrg => ({
  id,
  name: id,
  slug: id,
  github,
  plan: PLAN,
  creditsCents: 0,
  usage: [],
  projects: [],
  links: { manage: "", credits: "" },
  integration: [],
  ...over,
});

const project = (remote: string): Project => ({ path: `/p/${remote}`, name: remote, space: null, lastSelected: "", remote }) as Project;

beforeEach(() => store.clear());

describe("orgForRepo", () => {
  it("runs a repo under the one org that links its owner, in any case", () => {
    const a = org("a", ["Pennant-HQ"]);
    const pick = orgForRepo([a, org("b", ["other"])], "pennant-hq/pennant");
    expect(pick).toEqual({ kind: "org", org: a });
    expect(cloudOpen(pick)).toBe(true);
  });

  it("counts an org already holding the project as owning it", () => {
    const a = org("a", [], { projects: [{ slug: "x/app", branch: "main", status: "ready", apps: 1, builtAt: null, build: null }] });
    expect(orgForRepo([a], "x/app")).toEqual({ kind: "org", org: a });
  });

  it("answers none where no org claims the repo", () => {
    const pick = orgForRepo([org("a", ["someone"])], "x/app");
    expect(pick.kind).toBe("none");
    expect(cloudOpen(pick)).toBe(false);
  });

  it("asks only when two orgs claim it, and keeps the answer", () => {
    const a = org("a", ["x"]);
    const b = org("b", ["x"]);
    expect(orgForRepo([a, b], "x/app")).toEqual({ kind: "ask", orgs: [a, b] });
    expect(cloudOpen(orgForRepo([a, b], "x/app"))).toBe(false);
    chooseOrg("X/App", "b");
    expect(chosenOrg("x/app")).toBe("b");
    expect(orgForRepo([a, b], "x/app", chosenOrg("x/app"))).toEqual({ kind: "org", org: b });
    // A pick naming an org that no longer claims it asks again.
    expect(orgForRepo([a, b], "x/app", "gone").kind).toBe("ask");
  });

  it("keeps Cloud off only with no paid plan and no credit", () => {
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: null })], "x/app"))).toBe(false);
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: { ...PLAN, status: "canceled" } })], "x/app"))).toBe(false);
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: { ...PLAN, status: "past_due" } })], "x/app"))).toBe(true);
    const free = { ...PLAN, name: "free", priceCents: 0, includedCents: 0 };
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: free })], "x/app"))).toBe(false);
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: free, creditsCents: 500 })], "x/app"))).toBe(true);
    expect(cloudOpen(orgForRepo([org("a", ["x"], { plan: null, creditsCents: 500 })], "x/app"))).toBe(true);
  });
});

describe("needsSetup", () => {
  it("names the org where Cloud is open and the base isn't ready", () => {
    const a = org("a", ["x"]);
    expect(needsSetup([a], "x/app")).toBe(a);
    const ready = org("a", ["x"], { projects: [{ slug: "x/app", branch: "main", status: "ready", apps: 1, builtAt: null, build: null }] });
    expect(needsSetup([ready], "x/app")).toBeNull();
    // An out-of-date base is still a base to start on.
    const dated = org("a", ["x"], { projects: [{ slug: "x/app", branch: "main", status: "out_of_date", apps: 1, builtAt: null, build: null }] });
    expect(needsSetup([dated], "x/app")).toBeNull();
    expect(needsSetup([org("a", ["x"], { plan: null })], "x/app")).toBeNull();
    expect(needsSetup(null, "x/app")).toBeNull();
  });
});

describe("projectRows", () => {
  it("adds attached repos the org owns, once, after its saved ones", () => {
    const saved = { slug: "x/one", branch: "main", status: "ready" as const, apps: 2, builtAt: null, build: null };
    const a = org("a", ["x"], { projects: [saved] });
    const rows = projectRows(a, [a], [
      project("github.com/x/one"),
      project("github.com/x/two"),
      project("github.com/x/two"),
      project("github.com/y/three"),
      project("gitlab.com/x/four"),
    ]);
    expect(rows.map((r) => [r.slug, r.status])).toEqual([
      ["x/one", "ready"],
      ["x/two", "not_set_up"],
    ]);
  });
});

describe("parseDotenv", () => {
  it("reads keys, quotes, exports and comments", () => {
    const text = `# db\nDATABASE_URL="postgres://a b"\nexport KEY='v=1'\nPLAIN=x # note\nBAD LINE\n=nothing\nKEY=later\n`;
    expect(parseDotenv(text)).toEqual([
      { name: "DATABASE_URL", value: "postgres://a b" },
      { name: "KEY", value: "later" },
      { name: "PLAIN", value: "x" },
    ]);
  });
});

describe("withDetected", () => {
  it("fills what nothing saved from the checkout and marks it", () => {
    const { setup, detected } = withDetected(
      {
        slug: "x/app",
        branch: "main",
        status: "not_set_up",
        runtime: "Node 20",
        install: "",
        workspace: null,
        apps: [{ name: "web", path: "apps/web", enabled: false, build: "mine", test: "" }],
        env: ["A"],
        build: null,
      },
      {
        runtime: "Node 22.19 · pnpm 10.4",
        install: "pnpm install --frozen-lockfile",
        workspace: "pnpm workspace",
        apps: [
          { name: "web", path: "apps/web", build: "pnpm --filter web build", test: "pnpm --filter web test" },
          { name: "api", path: "apps/api", build: "pnpm --filter api build", test: null },
        ],
      },
    );
    expect(setup.runtime).toBe("Node 20");
    expect(setup.install).toBe("pnpm install --frozen-lockfile");
    expect(setup.apps).toEqual([
      { name: "web", path: "apps/web", enabled: false, build: "mine", test: "pnpm --filter web test" },
      { name: "api", path: "apps/api", enabled: true, build: "pnpm --filter api build", test: "" },
    ]);
    expect(setup.env).toEqual([{ name: "A", value: null }]);
    expect([...detected].sort()).toEqual(["apps/api:build", "apps/web:test", "install"]);
  });

  it("adds the env example's names nothing saved, empty", () => {
    const { setup } = withDetected(null, {
      runtime: "Node · pnpm 11.9 · Rust",
      install: null,
      workspace: null,
      apps: [],
      env: ["DATABASE_URL", "API_KEY"],
    });
    expect(setup.env).toEqual([
      { name: "DATABASE_URL", value: "" },
      { name: "API_KEY", value: "" },
    ]);
    const saved = withDetected(
      { slug: "x/app", branch: "main", status: "ready", runtime: "", install: "", workspace: null, apps: [], env: ["API_KEY"], build: null },
      { runtime: null, install: null, workspace: null, apps: [], env: ["DATABASE_URL", "API_KEY"] },
    );
    expect(saved.setup.env).toEqual([
      { name: "API_KEY", value: null },
      { name: "DATABASE_URL", value: "" },
    ]);
  });

  it("carries a saved variable's sensitive mark onto its row, so a save sends it back", () => {
    const { setup } = withDetected(
      {
        slug: "x/app",
        branch: "main",
        status: "ready",
        runtime: "",
        install: "",
        workspace: null,
        apps: [],
        env: ["A", "B"],
        sensitive: ["B"],
        build: null,
      },
      null,
    );
    expect(setup.env).toEqual([
      { name: "A", value: null },
      { name: "B", value: null, sensitive: true },
    ]);
  });
});

describe("typedOverSaved", () => {
  const web = { name: "web", path: "app-1", enabled: true, build: "make", test: "" };
  const saved = {
    branch: "dev",
    runtime: "Node 22",
    install: "pnpm install",
    workspace: "pnpm workspace",
    apps: [web],
    env: [
      { name: "API_KEY", value: null },
      { name: "PORT", value: null },
    ],
  };
  const blank = { branch: "", runtime: "", install: "", workspace: null, apps: [], env: [] };

  it("keeps everything saved that was not typed, secrets included", () => {
    expect(typedOverSaved(saved, { ...blank, runtime: "Node 24" })).toEqual({ ...saved, runtime: "Node 24" });
    expect(typedOverSaved(saved, blank)).toEqual(saved);
  });

  it("puts what was typed ahead of every saved row", () => {
    const { env } = typedOverSaved(saved, { ...blank, env: [{ name: "PORT", value: "80" }, { name: "", value: "" }] });
    expect(env).toEqual([{ name: "PORT", value: "80" }, { name: "", value: "" }, ...saved.env]);
  });

  it("numbers a new app past a saved one, never over it", () => {
    const added = (path: string) => ({ name: "", path, enabled: true, build: "b", test: "" });
    const { apps } = typedOverSaved(saved, { ...blank, apps: [added("app-1"), added("app-2")] });
    expect(apps.map((a) => a.path)).toEqual(["app-2", "app-3", "app-1"]);
    expect(apps[2]).toEqual(web);
  });
});

describe("envToSave", () => {
  it("sends a typed value ahead of the saved one, which the server then takes", () => {
    const env = [{ name: " PORT ", value: "80" }, { name: "PORT", value: null }, { name: "", value: "x" }];
    expect(envToSave(env)).toEqual([{ name: "PORT", value: "80" }, { name: "PORT", value: null }]);
  });

  it("never lets a blank row erase a saved value, and still sends a new blank one", () => {
    const env = [{ name: "API_KEY", value: "" }, { name: "NEW", value: "" }, { name: "API_KEY", value: null }];
    expect(envToSave(env)).toEqual([{ name: "NEW", value: "" }, { name: "API_KEY", value: null }]);
  });
});

describe("formatting", () => {
  it("draws clocks and prices", () => {
    expect(clock(76_000)).toBe("1:16");
    expect(clock(3_725_000)).toBe("1:02:05");
    expect(price(2000)).toBe("$20 a month");
    expect(price(1950)).toBe("$19.50 a month");
  });

  it("gives a bar per day of the period, none for days ahead", () => {
    const bars = usageBars(PLAN, [{ day: "2026-11-19", seconds: 3600, cents: 10 }], Date.parse("2026-11-20T12:00:00Z"));
    expect(bars.length).toBe(30);
    expect(bars.slice(0, 4)).toEqual([0, 3600, 0, null]);
  });
});

describe("orgs on the page and in the machine menu", () => {
  it("lists every org claiming a repo, and says each one's plan and hours left", () => {
    const a = org("a", ["x"], { slug: "pennant-hq", usage: [{ day: "2026-11-19", seconds: 62 * 3600, cents: 620 }] });
    const b = org("b", ["X"], { slug: "acme-labs", plan: null });
    expect(claimingOrgs([a, b, org("c", ["y"])], "x/app")).toEqual([a, b]);
    expect(hoursLeft(a)).toBe(138);
    expect(planLine(a)).toBe("Starter · 138 h");
    expect(hoursLeft(b)).toBeNull();
    expect(planLine(b)).toBe("No plan");
    expect(planLine(org("big", [], { plan: { ...PLAN, name: "Pro", includedCents: 12000 } }))).toBe("Pro · 1,200 h");
  });

  it("opens Cloud to a Free org holding credit, and only then", () => {
    const free = { ...PLAN, name: "Free", priceCents: 0, includedCents: 0 };
    const broke = org("f", ["x"], { plan: free, creditsCents: 0 });
    const trial = org("f", ["x"], { plan: free, creditsCents: 500 });
    expect(cloudOpen(orgForRepo([broke], "x/app"))).toBe(false);
    expect(planLine(broke)).toBe("No plan");
    expect(cloudOpen(orgForRepo([trial], "x/app"))).toBe(true);
    expect(hoursLeft(trial)).toBe(50);
    expect(planLine(trial)).toBe("Free · 50 h");
  });

  it("shows the org last picked on the page, else the first on a plan", () => {
    const bare = org("bare", [], { plan: null });
    const paid = org("paid", []);
    expect(pageOrg([bare, paid])).toBe(paid);
    pickPageOrg("bare");
    expect(pageOrg([bare, paid])).toBe(bare);
    expect(pageOrg([paid], "gone")).toBe(paid);
    expect(pageOrg([])).toBeNull();
  });

  it("Set up opens the project under the org that runs it, whatever the page showed", () => {
    const a = org("a", ["acme"]);
    const b = org("b", ["octo"]);
    pickPageOrg("a");
    const setUp = needsSetup([a, b], "octo/app")!;
    expect(setUp).toBe(b);
    openCloudProject("octo/app", setUp.id);
    expect(pageOrg([a, b])).toBe(b);
    expect(takeCloudRoute()).toBe("octo/app");
    expect(takeCloudRoute()).toBeNull();
  });
});
