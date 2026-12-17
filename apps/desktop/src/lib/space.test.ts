import { describe, expect, it } from "vitest";

import {
  activeSpace,
  allowedInSpace,
  displayPath,
  inSpace,
  moveSpace,
  orderProjects,
  sessionInSpace,
  sessionSpace,
  spaceNames,
} from "@/lib/space";
import { attachPick } from "@/lib/attachPick";
import { qualify } from "@/lib/transport";
import type { Project } from "@/types/events";

const project = (path: string, space: string | null): Project => ({
  path,
  name: path,
  space,
  lastSelected: "2026-08-01T00:00:00Z",
});

const projects = [
  project("/work/api", "Work"),
  project("/work/web", "Work"),
  project("/me/blog", "Personal"),
  project("/me/scratch", null),
];

describe("spaces", () => {
  it("lists tags and declared names as one set, declared order first", () => {
    expect(spaceNames(projects)).toEqual(["Personal", "Work"]);
    // A space just made holds nothing, and a name is not doubled by being both
    // declared and carried. The reader's own arrangement leads; a tag they have
    // never declared follows it.
    expect(spaceNames(projects, ["Work", "Side"])).toEqual([
      "Work",
      "Side",
      "Personal",
    ]);
  });

  it("steps a space one place and refuses to fall off either end", () => {
    const names = ["Work", "Side", "Personal"];
    expect(moveSpace(names, "Side", -1)).toEqual(["Side", "Work", "Personal"]);
    expect(moveSpace(names, "Side", 1)).toEqual(["Work", "Personal", "Side"]);
    // The ends are where the buttons are disabled, so a move arriving anyway
    // must not wrap the space around to the other end.
    expect(moveSpace(names, "Work", -1)).toEqual(names);
    expect(moveSpace(names, "Personal", 1)).toEqual(names);
    expect(moveSpace(names, "Gone", 1)).toEqual(names);
  });

  it("falls back to every project when the stored space no longer exists", () => {
    expect(activeSpace(projects, "Work")).toBe("Work");
    expect(activeSpace(projects, "Gone")).toBeNull();
    // An empty space is still a space, or switching to one just made would
    // silently show every session in the app.
    expect(activeSpace(projects, "Side", ["Side"])).toBe("Side");
  });

  it("holds only its own projects, and holds all of them with no space", () => {
    expect(inSpace(projects, "Work").map((p) => p.path)).toEqual([
      "/work/api",
      "/work/web",
    ]);
    expect(inSpace(projects, null)).toHaveLength(4);
    expect(inSpace(projects, "Side")).toEqual([]);
  });

  it("hides a session whose project is filed elsewhere or nowhere", () => {
    expect(sessionInSpace(projects, "Work", "/work/api")).toBe(true);
    expect(sessionInSpace(projects, "Work", "/me/blog")).toBe(false);
    expect(sessionInSpace(projects, "Work", "/me/scratch")).toBe(false);
    // Nothing is hidden until a space is chosen, including a project the app
    // has never heard of.
    expect(sessionInSpace(projects, null, "/elsewhere")).toBe(true);
  });

  it("names the one space a session is filed in", () => {
    expect(sessionSpace(projects, "/work/api")).toBe("Work");
    expect(sessionSpace(projects, "/me/blog")).toBe("Personal");
    expect(sessionSpace(projects, "/me/scratch")).toBeNull();
    expect(sessionSpace(projects, "/elsewhere")).toBeNull();
  });

  it("refuses to announce a session it cannot place, but only under a space", () => {
    // The index carries one side of the archived split at a time, so an
    // unknown project is not a project filed here.
    expect(allowedInSpace(projects, "Work", null)).toBe(false);
    expect(allowedInSpace(projects, "Work", "/me/blog")).toBe(false);
    expect(allowedInSpace(projects, "Work", "/work/api")).toBe(true);
    // Nothing is refused before a space is chosen, unknown included.
    expect(allowedInSpace(projects, null, undefined)).toBe(true);
  });

  it("drops the leading slash and nothing else", () => {
    expect(displayPath("/Users/y/proj")).toBe("Users/y/proj");
    expect(displayPath("C:/proj")).toBe("C:/proj");
    expect(displayPath(qualify("/srv/proj", "box"))).toBe("srv/proj");
  });
});

describe("orderProjects", () => {
  const vps = project("dray://vps/root/app", null);
  const merged = [...projects, vps];
  const paths = (list: Project[]) => list.map((p) => p.path);

  it("keeps the merged order when nothing is stored", () => {
    expect(paths(orderProjects(merged, []))).toEqual(paths(merged));
  });

  it("puts a remote project where the reader dropped it", () => {
    const order = [vps.path, ...paths(projects)];
    expect(paths(orderProjects(merged, order))).toEqual(order);
  });

  it("puts a project the order never named last", () => {
    expect(paths(orderProjects(merged, [vps.path, "/work/api"]))).toEqual([
      vps.path,
      "/work/api",
      "/work/web",
      "/me/blog",
      "/me/scratch",
    ]);
  });
});

describe("sessionInSpace on a machine without the project", () => {
  it("files an attach pick under its project's space", () => {
    const filed = [{ ...project("/work/api", "Work"), remote: "github.com/a/api" }];
    const pick = attachPick("github.com/a/api", "devbox");
    expect(sessionInSpace(filed, "Work", pick)).toBe(true);
    expect(sessionInSpace(filed, "Home", pick)).toBe(false);
    expect(sessionInSpace(filed, "Work", attachPick("github.com/a/other", "devbox"))).toBe(false);
  });
});
