import { describe, expect, it } from "vitest";

import { keyOfPath, leadPath } from "@/lib/projectGroups";
import { isNoProjectPick, isScratchPath, NO_PROJECT_KEY, noProjectPick, projectTitle } from "@/lib/scratch";
import { sessionInSpace } from "@/lib/space";
import { serverOfPath } from "@/lib/transport";

const local = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
const remote = "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3";

describe("scratch", () => {
  // The same cases as `only_a_scratch_folder_reads_as_one` in dray-proto.
  it("reads only a scratch folder as one", () => {
    expect(isScratchPath(local)).toBe(true);
    expect(isScratchPath(remote)).toBe(true);
    expect(isScratchPath(`${local}/`)).toBe(true);
    expect(isScratchPath("C:\\Users\\me\\.dray\\scratch\\2026-12-07-notes-a1b2c3")).toBe(true);
    expect(isScratchPath("/home/me/.dray/scratch")).toBe(false);
    expect(isScratchPath("/home/me/code/scratch/notes")).toBe(false);
    expect(isScratchPath("/home/me/code/2026-12-07-notes-a1b2c3")).toBe(false);
    expect(isScratchPath("/home/me/.dray/scratch/2026-12-07-notes-a1b2cz")).toBe(false);
    expect(isScratchPath(`${local}/sub`)).toBe(false);
  });

  it("keeps the picked machine on the pick", () => {
    expect(serverOfPath(noProjectPick("vps1"))).toBe("vps1");
    expect(isNoProjectPick(noProjectPick("vps1"))).toBe(true);
    expect(isNoProjectPick(noProjectPick())).toBe(true);
    expect(isNoProjectPick("/home/me/app")).toBe(false);
  });

  it("groups every machine's scratch tasks under one heading", () => {
    expect(keyOfPath([], local)).toBe(NO_PROJECT_KEY);
    expect(leadPath([], remote)).toBe(NO_PROJECT_KEY);
    expect(projectTitle(remote)).toBe("No project");
    expect(projectTitle("/home/me/app")).toBe("app");
  });

  it("shows a scratch task in every space", () => {
    expect(sessionInSpace([], "work", local)).toBe(true);
    expect(sessionInSpace([], "work", "/home/me/app")).toBe(false);
  });
});
