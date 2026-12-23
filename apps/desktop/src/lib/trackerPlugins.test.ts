import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { parseIdentifier, sameIssue, shortIdentifier, tagNames, taggedIssue, trackerOf } from "@/lib/issue";
import { canSwitchTracker, connectedTrackers, effectiveTracker } from "@/lib/issueTracker";
import {
  fieldUrl,
  hasPriority,
  isPluginTracker,
  parsePluginAddress,
  pluginScopes,
  setTrackerPlugins,
  trackerName,
} from "@/lib/trackerPlugins";
import type { TrackerField, TrackerPlugin } from "@/types/events";

const plugin = (id: string, more: Partial<TrackerPlugin> = {}): TrackerPlugin => ({
  id,
  name: id.toUpperCase(),
  icon: null,
  listed: null,
  maker: null,
  account: { tracker: id, userId: "", userName: "ada", orgName: "Org" },
  fields: [],
  scopes: ["assigned", "all"],
  commands: ["priority"],
  ...more,
});

beforeEach(() => setTrackerPlugins([plugin("jira"), plugin("trello", { commands: [], account: null, scopes: ["all"] })]));
afterEach(() => setTrackerPlugins(null));

describe("a plugin's address", () => {
  // The same cases as `an_address_in_prose_needs_its_plugin_installed`.
  it("is read where its plugin is installed, and nowhere else", () => {
    expect(parseIdentifier("jira:WEB-3),")).toBe("jira:WEB-3");
    expect(parseIdentifier("Jira:WEB-3.")).toBe("jira:WEB-3");
    expect(parseIdentifier("trello:aB3dE6gH")).toBe("trello:aB3dE6gH");
    expect(parseIdentifier("jira:WEB-3/x")).toBeNull();
    expect(parsePluginAddress("note:WEB-3")).toBeNull();
  });

  it("leaves the other trackers' spellings alone", () => {
    expect(parseIdentifier("localhost:8929/group/project#12")).toBe("localhost:8929/group/project#12");
    expect(trackerOf("localhost:8929/group/project#12")).toBe("gitlab");
    expect(trackerOf("DRA-53")).toBe("linear");
    expect(trackerOf("jira:WEB-3")).toBe("jira");
    expect(trackerOf("gone:WEB-3")).toBe("gone");
  });

  it("is short on a row and the same in any case", () => {
    expect(shortIdentifier("jira:WEB-3")).toBe("WEB-3");
    expect(sameIssue("jira:web-3", "jira:WEB-3")).toBe(true);
    expect(tagNames("jira:WEB-3", "WEB-3")).toBe(true);
    expect(tagNames("jira:WEB-3", "WEB-4")).toBe(false);
    expect(tagNames("DRA-3", "DRA-3")).toBe(true);
  });

  it("finds the issue a bare tag names, one spelled exactly so first", () => {
    const [jira, linear] = [{ identifier: "jira:WEB-3" }, { identifier: "WEB-3" }];
    expect(taggedIssue([jira], "WEB-3")).toBe(jira);
    expect(taggedIssue([jira, linear], "WEB-3")).toBe(linear);
    expect(taggedIssue([jira], "WEB-4")).toBeUndefined();
  });
});

describe("what a tracker is and does", () => {
  it("answers for the built-in ones and the plugins alike", () => {
    expect([trackerName("linear"), trackerName("jira")]).toEqual(["Linear", "JIRA"]);
    expect([isPluginTracker("gitlab"), isPluginTracker("jira")]).toEqual([false, true]);
    expect([hasPriority("linear"), hasPriority("github"), hasPriority("jira"), hasPriority("trello")]).toEqual([true, false, true, false]);
    expect(pluginScopes("trello")).toEqual([{ value: "all", label: "All" }]);
  });

  it("is connected where it has an account", () => {
    const connected = connectedTrackers({ linear: null, github: null, plugins: [plugin("jira"), plugin("trello", { account: null })] });
    expect(connected).toEqual({ linear: false, github: false, gitlab: false, jira: true, trello: false });
    expect(effectiveTracker("linear", connected)).toBe("jira");
    expect(canSwitchTracker(connected)).toBe(false);
    expect(canSwitchTracker({ ...connected, github: true })).toBe(true);
  });

  it("reads a server from before plugins", () => {
    expect(connectedTrackers({ linear: null, github: null } as never)).toEqual({ linear: false, github: false, gitlab: false });
  });
});

describe("where a field is found", () => {
  const field = (url: string): TrackerField => ({ id: "token", label: "Token", secret: true, optional: false, url });

  // The same cases as `a_field_names_its_page_with_what_is_filled_in`.
  it("puts another field's answer in the address", () => {
    expect(fieldUrl(field("{site}/keys"), { site: "acme.example.com/" })).toBe("https://acme.example.com/keys");
    expect(fieldUrl(field("https://t.co/a?key={key}"), { key: "a b&c" })).toBe("https://t.co/a?key=a%20b%26c");
    expect(fieldUrl(field("{site}/keys"), {})).toBeNull();
    expect(fieldUrl(field("javascript:alert(1)"), {})).toBeNull();
  });
});
