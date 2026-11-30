import { describe, expect, it } from "vitest";

import { libraryItems, linkLabel } from "@/lib/library";
import type { Library } from "@/types/events";

const library: Library = {
  docs: [
    { path: "/b/docs/marketing/weekly-review.md", rel: "marketing/weekly-review.md", modified: "2026-11-30T10:00:00Z" },
    { path: "/b/docs/plan.md", rel: "plan.md", modified: "2026-11-28T10:00:00Z" },
  ],
  links: [
    { id: "l1", url: "http://100.66.247.24:4401/", byYou: false, added: "2026-11-29T10:00:00Z" },
    { id: "l2", url: "https://example.com/dash", title: "Dashboard", byYou: true, added: "2026-11-27T10:00:00Z" },
  ],
  pinned: ["link:l2", "doc:plan.md"],
};

describe("libraryItems", () => {
  it("puts pins first in pin order, then the rest newest first", () => {
    expect(libraryItems(library, "all").map((i) => i.key)).toEqual([
      "link:l2",
      "doc:plan.md",
      "doc:marketing/weekly-review.md",
      "link:l1",
    ]);
  });

  it("filters by kind, keeping pins on top", () => {
    expect(libraryItems(library, "docs").map((i) => i.key)).toEqual(["doc:plan.md", "doc:marketing/weekly-review.md"]);
    expect(libraryItems(library, "links").map((i) => i.key)).toEqual(["link:l2", "link:l1"]);
  });

  it("names a doc by file without its extension, its folder beside", () => {
    const doc = libraryItems(library, "docs").find((i) => i.key === "doc:marketing/weekly-review.md")!;
    expect([doc.name, doc.meta]).toEqual(["weekly-review", "marketing"]);
  });

  it("prefers a doc's heading to its file name", () => {
    const titled = { ...library, docs: [{ ...library.docs[1], title: "December plan" }] };
    expect(libraryItems(titled, "docs")[0].name).toBe("December plan");
  });

  it("names a link by title, else by its address", () => {
    const [titled, bare] = libraryItems(library, "links");
    expect([titled.name, titled.meta]).toEqual(["Dashboard", "example.com"]);
    expect([bare.name, bare.meta]).toEqual(["100.66.247.24:4401", null]);
  });

  it("ignores a pin whose item is gone", () => {
    expect(libraryItems({ ...library, pinned: ["doc:gone.md"] }, "all")).toHaveLength(4);
  });
});

describe("linkLabel", () => {
  it("drops the scheme and a lone trailing slash", () => {
    expect(linkLabel("https://a.dev/x/")).toBe("a.dev/x");
    expect(linkLabel("http://h:1/")).toBe("h:1");
  });
});
