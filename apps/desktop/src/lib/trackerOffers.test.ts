import { describe, expect, it } from "vitest";

import { pluginMaker, trackerOffers } from "@/lib/trackerOffers";
import type { IntegrationsView, PluginListing, TrackerPlugin } from "@/types/events";

const login = (tracker: string) => ({ tracker, userId: "maya-k", userName: "Maya", orgName: "" });
const view = (over: object) => ({ linear: null, github: null, gitlab: null, gitlabReading: false, off: [], on: [], plugins: [], ...over }) as IntegrationsView;
const listing = (name: string, kind = "issues") => ({ name, title: name.toUpperCase(), kind }) as PluginListing;
const ids = (offers: { id: string }[]) => offers.map((o) => o.id);

describe("trackerOffers", () => {
  it("leads with the built-in ones, saying who is signed in", () => {
    const { builtIn } = trackerOffers(view({ github: login("github"), gitlabReading: true }), []);
    expect(ids(builtIn)).toEqual(["github", "linear", "gitlab"]);
    expect([builtIn[0].signedIn, builtIn[1].signedIn, builtIn[2].reading]).toEqual(["maya-k", undefined, true]);
  });

  it("leaves out what is on Issues, and puts back what was signed out since", () => {
    expect(ids(trackerOffers(view({ linear: login("linear"), github: login("github"), on: ["github"] }), []).builtIn)).toEqual(["gitlab"]);
    expect(ids(trackerOffers(view({ on: ["github"] }), []).builtIn)).toContain("github");
  });

  it("offers an installed plugin before the listed ones, once each", () => {
    const trello = { id: "trello", name: "Trello", account: null } as TrackerPlugin;
    const jira = { id: "jira", name: "Jira", account: login("jira") } as TrackerPlugin;
    const { plugins } = trackerOffers(view({ plugins: [trello, jira] }), [listing("asana"), listing("jira"), listing("trello"), listing("nimbus", "sandbox")]);
    expect(ids(plugins)).toEqual(["trello", "asana"]);
    expect([!!plugins[0].plugin, !!plugins[0].listing, !!plugins[1].plugin]).toEqual([true, true, false]);
  });

  it("says who made one by its own install, never a listing of the same name", () => {
    const made = { author: "ada", source: null };
    const listed = listing("jira");
    expect(pluginMaker({ id: "jira", maker: made } as TrackerPlugin, listed)).toEqual(made);
    expect(pluginMaker({ id: "jira", maker: null } as TrackerPlugin, listed)).toBeNull();
    expect(pluginMaker(null, listed)?.author).toBe(listed.author);
    expect(pluginMaker(null, undefined)).toBeNull();
  });
});
