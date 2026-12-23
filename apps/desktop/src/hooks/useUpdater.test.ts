import { describe, expect, it } from "vitest";

import { afterFailedCheck, dueOnFocus, localTurnRunning } from "./useUpdater";

const MIN = 60 * 1000;

describe("dueOnFocus", () => {
  it("checks when nothing has checked yet", () => {
    expect(dueOnFocus(null, 0)).toBe(true);
  });

  it("waits out the first 15 minutes after a check", () => {
    expect(dueOnFocus(0, 1 * MIN)).toBe(false);
    expect(dueOnFocus(0, 15 * MIN)).toBe(false);
  });

  it("checks once more than 15 minutes have passed", () => {
    expect(dueOnFocus(0, 15 * MIN + 1)).toBe(true);
  });
});

describe("afterFailedCheck", () => {
  it("takes down the bar of a download that was cut off", () => {
    expect(afterFailedCheck({ state: "downloading", version: "0.53.0", percent: 43 })).toBeNull();
  });

  it("keeps an update already downloaded, and nothing where there was nothing", () => {
    const ready = { state: "ready", version: "0.53.0", notes: null } as const;
    expect(afterFailedCheck(ready)).toBe(ready);
    expect(afterFailedCheck(null)).toBeNull();
  });
});

describe("localTurnRunning", () => {
  const servers: Record<string, string> = { remote: "vps", sandbox: "boat:sbx" };
  const serverOf = (id: string) => servers[id] ?? "local";

  it("waits on a turn running on this machine", () => {
    expect(localTurnRunning({ here: "in_progress", remote: "idle" }, serverOf)).toBe(true);
  });

  it("never waits on a turn running on a remote server or sandbox", () => {
    expect(localTurnRunning({ remote: "in_progress", sandbox: "in_progress", here: "completed" }, serverOf)).toBe(false);
  });
});
