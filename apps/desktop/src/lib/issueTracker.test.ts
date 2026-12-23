import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  accountLine,
  canSwitchTracker,
  carryGithub,
  connectedTrackers,
  effectiveTracker,
  trackerOnPage,
  trackersOnIssues,
} from "@/lib/issueTracker";

const both = { linear: true, github: true };

describe("effectiveTracker", () => {
  it("honours the pick where there is something behind it", () => {
    expect(effectiveTracker("github", both)).toBe("github");
    expect(effectiveTracker("linear", both)).toBe("linear");
  });

  /// The whole reason this is a function rather than the stored value. A reader
  /// who disconnects the tracker they last picked should land on the one they
  /// still have — where honouring the pick would open an empty page with a chip
  /// row that has nothing to flip to.
  it("falls to whichever tracker is actually connected", () => {
    expect(effectiveTracker("linear", { linear: false, github: true })).toBe("github");
    expect(effectiveTracker("github", { linear: true, github: false })).toBe("linear");
  });

  /// With neither connected the pick stands, because the page then draws its
  /// empty state and the pick is what decides which half of it is offered.
  it("keeps the pick where neither is connected", () => {
    expect(effectiveTracker("github", { linear: false, github: false })).toBe("github");
  });
});

describe("canSwitchTracker", () => {
  /// One tracker is not a choice: a control that can only say what it already
  /// says is chrome.
  it("is true only where both are connected", () => {
    expect(canSwitchTracker(both)).toBe(true);
    expect(canSwitchTracker({ linear: true, github: false })).toBe(false);
    expect(canSwitchTracker({ linear: false, github: false })).toBe(false);
  });
});

describe("connectedTrackers", () => {
  /// A read that has not landed yet reads as neither, not as Linear — the
  /// alternative is the page claiming a connection for one frame and taking it
  /// away again.
  it("reads a missing answer as nothing connected", () => {
    expect(connectedTrackers(null)).toEqual({ linear: false, github: false, gitlab: false });
  });

  it("reads each account independently", () => {
    const account = {
      tracker: "github" as const,
      userId: "maya-k",
      userName: "Maya",
      orgName: "github.com",
    };

    expect(connectedTrackers({ linear: null, github: account, plugins: [] })).toEqual({
      linear: false,
      github: true,
      gitlab: false,
    });
    // Signed in, and taken off Issues.
    expect(connectedTrackers({ linear: null, github: account, plugins: [], off: ["github"] })).toEqual({
      linear: false,
      github: false,
      gitlab: false,
    });
  });

  it("keys a plugin's by its id, connected only with an account", () => {
    const plugin = { id: "jira", name: "Jira", icon: null, listed: null, maker: null, fields: [], scopes: [], commands: [] };
    const account = { tracker: "jira", userId: "", userName: "Ada", orgName: "acme" };
    const read = (account_: typeof account | null) =>
      connectedTrackers({ linear: null, github: null, plugins: [{ ...plugin, account: account_ }] });

    expect(read(account)).toEqual({ linear: false, github: false, gitlab: false, jira: true });
    expect(read(null).jira).toBe(false);
    expect(effectiveTracker("linear", read(account))).toBe("jira");
  });

  /// A server from before plugins answers without the list.
  it("reads an older server's answer", () => {
    expect(connectedTrackers({ linear: null, github: null } as never)).toEqual({ linear: false, github: false, gitlab: false });
  });
});

const login = (tracker: string, userId = "maya-k") => ({ tracker, userId, userName: "Maya", orgName: "Acme" });

describe("trackersOnIssues", () => {
  const base = { linear: null, github: null, gitlab: null, plugins: [], off: [], on: [] };
  const ids = (over: object) => trackersOnIssues({ ...base, ...over }).map((r) => r.id);

  /// `gh` signed in for the rest of Dray is no pick for this page.
  it("shows the first screen to a new reader with gh and glab signed in", () => {
    expect(ids({ github: login("github"), gitlab: login("gitlab") })).toEqual([]);
  });

  it("lists what was put there, and a tracker signed in to for it", () => {
    expect(ids({ linear: login("linear"), github: login("github"), on: ["github"] })).toEqual(["linear", "github"]);
  });

  it("keeps one whose CLI was signed out since, with no account", () => {
    expect(trackersOnIssues({ ...base, on: ["github"] })).toEqual([{ id: "github", account: null }]);
    expect(trackersOnIssues({ ...base, on: ["gitlab"], gitlabReading: true })[0]).toMatchObject({ account: null, reading: true });
  });

  it("goes on showing GitHub from a server that keeps no such list", () => {
    const old = { linear: null, github: login("github"), plugins: [] };
    expect(trackersOnIssues(old).map((r) => r.id)).toEqual(["github"]);
    expect(trackersOnIssues({ ...old, off: ["github"] })).toEqual([]);
  });

  it("puts the page on the pick, or the first there is", () => {
    const rows = trackersOnIssues({ ...base, linear: login("linear"), github: login("github"), on: ["github"] });
    expect(trackerOnPage("github", rows)?.id).toBe("github");
    expect(trackerOnPage("jira", rows)?.id).toBe("linear");
    expect(trackerOnPage("jira", [])).toBeNull();
  });

  it("names an account by its login or its workspace", () => {
    expect([accountLine(login("github")), accountLine(login("linear")), accountLine({ ...login("trello"), orgName: "" })]).toEqual([
      "maya-k",
      "Acme, as Maya",
      "Maya",
    ]);
  });
});

/// Someone reading GitHub issues before the update must not meet the first
/// screen, and someone who takes GitHub off after it must not get it back.
describe("carryGithub", () => {
  const held = new Map<string, string>();
  beforeEach(() => {
    held.clear();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => held.get(k) ?? null,
      setItem: (k: string, v: string) => void held.set(k, v),
      removeItem: (k: string) => void held.delete(k),
    });
  });
  afterEach(() => vi.unstubAllGlobals());
  const view = { linear: null, github: login("github"), plugins: [], on: [], off: [] };

  it("carries a stored pick or repository over, once", () => {
    held.set("ade.issueTracker", '"github"');
    expect(carryGithub(view)).toBe(true);
    expect(carryGithub(view)).toBe(false);
    held.clear();
    held.set("ade.issueRepo", '"acme/website"');
    expect(carryGithub(view)).toBe(true);
  });

  it("leaves a new reader, and one who already answered, alone", () => {
    expect(carryGithub(view)).toBe(false);
    held.clear();
    held.set("ade.issueTracker", '"github"');
    expect(carryGithub({ ...view, off: ["github"] })).toBe(false);
  });

  it("waits while gh is signed out", () => {
    held.set("ade.issueTracker", '"github"');
    expect(carryGithub({ ...view, github: null })).toBe(false);
    expect(carryGithub(view)).toBe(true);
  });
});
