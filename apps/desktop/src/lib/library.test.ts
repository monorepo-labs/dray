import { describe, expect, it } from "vitest";

import { groupsIn, kindOfPath, libraryEntries, linkLabel, narrow } from "@/lib/library";
import type { Library } from "@/types/events";

const library: Library = {
  docs: [
    { path: "/b/docs/marketing/weekly-review.md", rel: "marketing/weekly-review.md", modified: "2026-11-30T10:00:00Z" },
    { path: "/b/docs/plan.md", rel: "plan.md", title: "December plan", modified: "2026-11-28T10:00:00Z" },
  ],
  items: [
    { id: "l1", kind: "link", target: "http://100.66.247.24:4401/", added: "2026-11-29T10:00:00Z" },
    { id: "l2", kind: "link", target: "https://example.com/dash", title: "Dashboard", added: "2026-11-27T10:00:00Z" },
    { id: "f1", kind: "file", target: "/home/u/shots/chart.png", added: "2026-11-26T10:00:00Z" },
  ],
  pinned: ["item:l2", "doc:plan.md"],
};

describe("libraryEntries", () => {
  it("puts pins first in pin order, then the rest newest first", () => {
    expect(libraryEntries(library).map((e) => e.key)).toEqual([
      "item:l2",
      "doc:plan.md",
      "doc:marketing/weekly-review.md",
      "item:l1",
      "item:f1",
    ]);
  });

  it("names each by title, else its file or address, with where it lives below", () => {
    const by = Object.fromEntries(libraryEntries(library).map((e) => [e.key, [e.name, e.where]]));
    expect(by["doc:marketing/weekly-review.md"]).toEqual(["weekly-review", "marketing"]);
    expect(by["doc:plan.md"]).toEqual(["December plan", null]);
    expect(by["item:l1"]).toEqual(["100.66.247.24:4401", "100.66.247.24:4401"]);
    expect(by["item:l2"]).toEqual(["Dashboard", "example.com/dash"]);
    expect(by["item:f1"]).toEqual(["chart", "/home/u/shots"]);
  });

  it("marks only filed items as removable", () => {
    expect(libraryEntries(library).filter((e) => e.filed).map((e) => e.key)).toEqual(["item:l2", "item:l1", "item:f1"]);
  });

  it("ignores a pin whose item is gone", () => {
    expect(libraryEntries({ ...library, pinned: ["doc:gone.md"] })).toHaveLength(5);
  });
});

describe("narrow", () => {
  const entries = libraryEntries(library);

  it("filters by group, keeping pins on top", () => {
    expect(narrow(entries, "docs", "").map((e) => e.key)).toEqual(["doc:plan.md", "doc:marketing/weekly-review.md"]);
    expect(narrow(entries, "images", "").map((e) => e.key)).toEqual(["item:f1"]);
  });

  it("searches the name and the second line, every word", () => {
    expect(narrow(entries, "all", "marketing").map((e) => e.key)).toEqual(["doc:marketing/weekly-review.md"]);
    expect(narrow(entries, "all", "example dash").map((e) => e.key)).toEqual(["item:l2"]);
    expect(narrow(entries, "links", "plan")).toEqual([]);
  });

  it("names the groups present, in filter order", () => {
    expect(groupsIn(entries)).toEqual(["docs", "links", "images"]);
  });
});

describe("kindOfPath", () => {
  it("reads a kind off the extension", () => {
    expect(["a.md", "a.PDF", "a.txt", "a.jpeg", "a.webm", "a.zip"].map(kindOfPath)).toEqual([
      "doc",
      "doc",
      "text",
      "image",
      "video",
      "file",
    ]);
  });
});

describe("linkLabel", () => {
  it("drops the scheme and a lone trailing slash", () => {
    expect(linkLabel("https://a.dev/x/")).toBe("a.dev/x");
    expect(linkLabel("http://h:1/")).toBe("h:1");
  });
});
