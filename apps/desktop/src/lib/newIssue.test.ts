import { describe, expect, it } from "vitest";

import { placeFor, placesOf, toNewIssue, trackerPage, unanswered, type IssueDraft } from "@/lib/newIssue";

const draft: IssueDraft = { tracker: "jira", place: "WEB", title: " Fix it ", body: " ", type: "Bug", priority: "none", labels: ["ui"] };
const WEB = { id: "WEB", name: "Website" };
const APP = { id: "APP", name: "App" };
const filters = { teams: [APP], projects: [WEB], labels: [], issueTypes: [], teamStates: {} };

describe("a new issue", () => {
  it("goes in a team, a repository or a plugin's project", () => {
    expect(toNewIssue(draft, "WEB")).toEqual({ title: "Fix it", body: null, team: null, project: "WEB", type: "Bug", priority: null, labels: ["ui"] });
    expect(toNewIssue({ ...draft, tracker: "github", priority: "high" }, "acme/web")).toMatchObject({ team: "acme/web", project: null, priority: "high" });
    expect(placesOf("jira", filters)).toEqual({ noun: "project", places: [WEB] });
    expect(placesOf("github", filters)).toEqual({ noun: "repository", places: [APP] });
    expect(placesOf("linear", null)).toEqual({ noun: "team", places: [] });
  });

  it("asks where only while there is a choice", () => {
    expect(placeFor(draft, [WEB, APP])).toBe("WEB");
    expect(placeFor({ ...draft, place: "GONE" }, [WEB, APP])).toBeNull();
    expect(placeFor({ ...draft, place: null }, [APP])).toBe("APP");
  });

  it("warns of a second one only where no answer came", () => {
    expect(unanswered({ kind: "offline", detail: "" }, "github", "created")).toBe(
      "GitHub didn't answer, so this may have been created. Look there before you try again.",
    );
    expect(unanswered({ kind: "other", detail: "no" }, "github", "created")).toBeNull();
  });

  it("warns of one where Dray's own connection went down with it", () => {
    for (const detail of [
      "lost the connection to box",
      "the connection closed before the server answered",
      "connection to dray-serve closed",
    ]) {
      expect(unanswered({ kind: "other", detail }, "github", "posted")).toBe(
        "No answer came back, so this may have been posted. Look in GitHub before you try again.",
      );
    }
    // Never sent.
    expect(unanswered({ kind: "other", detail: "box is not connected" }, "github", "posted")).toBeNull();
  });

  it("knows where to finish by hand", () => {
    expect(trackerPage("github", "acme/web", null)).toBe("https://github.com/acme/web/issues/new");
    expect(trackerPage("jira", null, "https://acme.example/browse/WEB-1")).toBe("https://acme.example");
    expect(trackerPage("jira", null, null)).toBeNull();
  });
});
