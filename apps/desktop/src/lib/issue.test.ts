import { describe, expect, it } from "vitest";

import {
  applyIssue,
  cutRange,
  insertIssue,
  filterIssues,
  groupIssues,
  bareIssueTag,
  issueSpan,
  issueTag,
  parseIdentifier,
  sameIssue,
  shortIdentifier,
  trackerOf,
} from "@/lib/issue";
import type { Issue, IssueStateKind } from "@/types/events";

describe("bareIssueTag", () => {
  const at = (text: string) => issueSpan(text, text.length);

  it("holds Return only on a bare # whose list is up and empty", () => {
    expect(bareIssueTag(at("fix #"), true, 0)).toBe(true);
    expect(bareIssueTag(at("fix #"), true, 3)).toBe(false);
    // Escape puts the list away, and Return sends again.
    expect(bareIssueTag(at("fix #"), false, 0)).toBe(false);
    expect(bareIssueTag(at("border #ff0000"), true, 0)).toBe(false);
    expect(bareIssueTag(at("fix it"), true, 0)).toBe(false);
  });
});

describe("issueSpan", () => {
  it("opens on a tag the caret is inside", () => {
    const text = "fix #DRA-53 now";
    // Caret just after the `3`.
    expect(issueSpan(text, 11)).toEqual({ start: 4, end: 11, query: "DRA-53" });
  });

  it("opens on a bare hash, which is the whole assigned list", () => {
    expect(issueSpan("#", 1)).toEqual({ start: 0, end: 1, query: "" });
  });

  it("stays shut on a hash that does not open a word", () => {
    // The colour case: a `#` mid-token is not a tag, and painting one would
    // open the picker on every hex value anybody types.
    expect(issueSpan("border #fff", 11)).not.toBeNull();
    expect(issueSpan("color:#fff", 10)).toBeNull();
  });

  it("reads the whole token, not the half before the caret", () => {
    // Backing up to fix a typo filters on the corrected whole — the same rule
    // the file picker follows, and what makes the correction visible.
    const span = issueSpan("#DRA-53", 4);
    expect(span?.query).toBe("DRA-53");
  });

  it("is null when the caret is not in a token at all", () => {
    expect(issueSpan("plain words", 5)).toBeNull();
    expect(issueSpan("#DRA-53 after", 13)).toBeNull();
  });
});

describe("picking several", () => {
  it("adds a tag in front of the token and keeps the query open", () => {
    const text = "fix #DR";
    const span = issueSpan(text, text.length)!;
    const next = insertIssue(text, span, text.length, "DRA-53", "Fix it");

    expect(next.text).toBe("fix #DRA-53 Fix it #DR");
    expect(issueSpan(next.text, next.caret)?.query).toBe("DR");
  });

  it("takes a tag back out with one of its spaces", () => {
    const text = "fix #DRA-53 Fix it #DR";
    const next = cutRange(text, text.length, 4, 18);

    expect(next).toEqual({ text: "fix #DR", caret: 7 });
  });

  it("takes the leading space where the tag ends the text", () => {
    expect(cutRange("fix #", 5, 4, 5)).toEqual({ text: "fix", caret: 3 });
  });
});

describe("applyIssue", () => {
  it("writes the identifier and the title, and leaves the caret past a space", () => {
    const span = issueSpan("fix #DRA", 8)!;
    const next = applyIssue("fix #DRA", span, "DRA-53", "Issue tracker integration");

    expect(next.text).toBe("fix #DRA-53 Issue tracker integration ");
    expect(next.caret).toBe(next.text.length);
  });

  it("keeps the rest of the line and does not double its space", () => {
    const span = issueSpan("fix #DR now", 7)!;
    const next = applyIssue("fix #DR now", span, "DRA-53", "Fix it");

    expect(next.text).toBe("fix #DRA-53 Fix it now");
    // Caret sits after the space, ready for the next word.
    expect(next.text.slice(next.caret)).toBe("now");
  });

  /// The string Rust's `tag_text` writes for `--issue`, so a tag picked from the
  /// menu and one appended by the CLI are the same thing.
  it("matches the shape the backend writes", () => {
    expect(issueTag("DRA-53", "One")).toBe("#DRA-53 One");
    // A title we never resolved leaves the identifier standing alone rather
    // than a trailing space nobody typed.
    expect(issueTag("DRA-53", "")).toBe("#DRA-53");
  });
});

describe("parseIdentifier", () => {
  it("takes a key and a number, and uppercases the key", () => {
    expect(parseIdentifier("DRA-53")).toBe("DRA-53");
    expect(parseIdentifier("dra-53")).toBe("DRA-53");
    // Trailing punctuation stops the scan rather than failing it.
    expect(parseIdentifier("DRA-53),")).toBe("DRA-53");
    expect(parseIdentifier("DRA-53:")).toBe("DRA-53");
    expect(parseIdentifier("note:DRA-53")).toBeNull();
  });

  it("refuses everything that is not one", () => {
    expect(parseIdentifier("fff")).toBeNull();
    expect(parseIdentifier("53")).toBeNull();
    expect(parseIdentifier("1-2")).toBeNull();
    expect(parseIdentifier("DRA-")).toBeNull();
  });

  /// GitHub's own cross-repo spelling, and the case is kept where Linear's is
  /// uppercased: GitHub is case-insensitive on a slug, so uppercasing one would
  /// reach the same issue and leave the reader's own sentence disagreeing with
  /// the repository they typed.
  it("takes a repository and a number, as written", () => {
    expect(parseIdentifier("monorepo-labs/dray#121")).toBe("monorepo-labs/dray#121");
    expect(parseIdentifier("Owner/Repo.js#7")).toBe("Owner/Repo.js#7");
    expect(parseIdentifier("a/b#1),")).toBe("a/b#1");
  });

  /// A GitLab host is lowercased as Rust names the issue by it; the path stays.
  it("lowercases a GitLab host and keeps its path as typed", () => {
    expect(parseIdentifier("Git.Corp:8443/g/p#5")).toBe("git.corp:8443/g/p#5");
    expect(parseIdentifier("GitLab.com/Acme/App#3")).toBe("gitlab.com/Acme/App#3");
    expect(parseIdentifier("Acme/Platform/App#2")).toBe("Acme/Platform/App#2");
    expect(parseIdentifier("My.Group/Sub/App#1")).toBe("my.group/Sub/App#1");
    expect(parseIdentifier("My.Org/Repo#1")).toBe("My.Org/Repo#1");
  });

  /// A link saved before the host was lowercased still names the tag's issue.
  it("matches a saved mixed-case GitLab host against a fresh parse", () => {
    const tag = parseIdentifier("Git.Corp:8443/g/p#5")!;
    expect(sameIssue("Git.Corp:8443/g/p#5", tag)).toBe(true);
    expect(sameIssue("git.corp:8443/g/p#5", tag)).toBe(true);
    expect(sameIssue("Git.Corp:8443/g/p#6", tag)).toBe(false);
    expect(sameIssue("Git.Corp:8443/g/P#5", tag)).toBe(false);
    expect(sameIssue("dra-53", "DRA-53")).toBe(true);
  });

  /// **A bare `#123` is refused on purpose.** A number alone is meaningful only
  /// relative to a repository, and prose is full of them.
  it("refuses a number with no repository, and a path with no number", () => {
    expect(parseIdentifier("123")).toBeNull();
    expect(parseIdentifier("/repo#1")).toBeNull();
    expect(parseIdentifier("owner/#1")).toBeNull();
    expect(parseIdentifier("owner/repo#")).toBeNull();
    expect(parseIdentifier("src/lib/issue.ts")).toBeNull();
  });
});

/// The frontend's copy of Rust's `IssueTracker::of`. Neither can call the
/// other, so the rule is pinned on both sides — this one decides what a tag
/// *opens*, that one what is *read*.
describe("trackerOf", () => {
  it("reads the tracker off the spelling alone", () => {
    expect(trackerOf("monorepo-labs/dray#121")).toBe("github");
    expect(trackerOf("DRA-53")).toBe("linear");
    expect(trackerOf("acme/platform/app#307")).toBe("gitlab");
    expect(trackerOf("gitlab.example.com/someone/app#3")).toBe("gitlab");
  });

  it("parses a GitLab reference with its nested groups", () => {
    expect(parseIdentifier("acme/platform/app#307).")).toBe("acme/platform/app#307");
    expect(parseIdentifier("acme//app#3")).toBeNull();
    expect(parseIdentifier("localhost:8929/acme/web-app#3")).toBe("localhost:8929/acme/web-app#3");
  });
});

describe("shortIdentifier", () => {
  /// Both surfaces that draw rows read one repository at a time, so the slug is
  /// on every row saying the same thing in the column with the least room.
  it("drops the repository, which every row beside it shares", () => {
    expect(shortIdentifier("monorepo-labs/dray#121")).toBe("#121");
    // A Linear identifier has no slug to drop and is left exactly as it is.
    expect(shortIdentifier("DRA-53")).toBe("DRA-53");
  });
});

const issue = (identifier: string, kind: IssueStateKind): Issue => ({
  tracker: "linear",
  id: `uuid-${identifier}`,
  identifier,
  title: identifier,
  url: `https://linear.app/x/issue/${identifier}`,
  state: { id: `state-${kind}`, name: "Whatever this team calls it", kind, color: "#000" },
  priority: "none",
  assignee: null,
  author: null,
  labels: [],
  team: "DRA",
  project: null,
  createdAt: "2026-08-20T00:00:00Z",
  pullRequests: [],
  issueType: null,
  updatedAt: "2026-08-27T00:00:00Z",
});

describe("groupIssues", () => {
  /// Started first and settled last, whatever order the list arrived in — the
  /// order work moves through, which is the order attention should reach it in.
  it("buckets by state kind, in the page's own order", () => {
    const groups = groupIssues([
      issue("DRA-1", "completed"),
      issue("DRA-2", "started"),
      issue("DRA-3", "backlog"),
      issue("DRA-4", "started"),
    ]);

    expect(groups.map((g) => g.label)).toEqual(["In Progress", "Backlog", "Done"]);
    expect(groups[0].issues.map((i) => i.identifier)).toEqual(["DRA-2", "DRA-4"]);
  });

  /// Grouping on the *kind*, not the name: a name is per-team prose, so a list
  /// spanning three teams would otherwise draw a dozen headings for what are
  /// really the same few states.
  it("gathers teams that name one state differently", () => {
    const a = issue("DRA-1", "started");
    const b = { ...issue("OPS-1", "started"), state: { id: "state-shipping", name: "Shipping", kind: "started" as const, color: "#000" } };

    expect(groupIssues([a, b])).toHaveLength(1);
  });

  it("drops empty buckets", () => {
    expect(groupIssues([])).toEqual([]);
  });

  /// The *kinds* are shared — which is what lets one page group both trackers —
  /// where the words are not: a GitHub issue is Open or Closed, never "Todo" or
  /// "Done", and a heading in the wrong vocabulary reads as the app describing
  /// some other tracker's workspace.
  /// Linear's vocabulary and only Linear's — a GitHub list is drawn flat under
  /// a two-way switch, so nothing there is ever filed under one of these.
  it("names the buckets in Linear's words", () => {
    const rows = [issue("DRA-1", "unstarted"), issue("DRA-2", "completed")];

    expect(groupIssues(rows).map((g) => g.label)).toEqual(["Todo", "Done"]);
  });
});

describe("filterIssues", () => {
  const rows = [
    { ...issue("DRA-53", "started"), title: "Add issue tracker integration" },
    { ...issue("DRA-9", "backlog"), title: "Worktree cleanup" },
  ];

  /// The tag gets typed lower case where the identifier is spelled upper.
  it("matches an identifier however it is cased", () => {
    expect(filterIssues(rows, "dra-5").map((i) => i.identifier)).toEqual(["DRA-53"]);
  });

  it("matches a word anywhere in the title", () => {
    expect(filterIssues(rows, "cleanup").map((i) => i.identifier)).toEqual(["DRA-9"]);
  });

  /// A bare `#` opens the picker on the whole assigned list, so an empty query
  /// narrows nothing.
  it("keeps everything for an empty query", () => {
    expect(filterIssues(rows, "  ")).toEqual(rows);
  });

  it("answers nothing rather than everything when nothing matches", () => {
    expect(filterIssues(rows, "zzz")).toEqual([]);
  });
});
