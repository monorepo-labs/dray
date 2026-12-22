import { describe, expect, it } from "vitest";

import {
  cachedScan,
  carryImport,
  forgetScans,
  IMPORT_CACHE_TTL_MS,
  repick,
  scanPair,
  sessionsIn,
  totalOf,
} from "@/lib/importSessions";
import type { ImportProject } from "@/types/events";

const projects: ImportProject[] = [
  { path: "/a", name: "a", attached: true, agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 2 }] },
  { path: "/b", name: "b", attached: false, agents: [{ harness: "pi", count: 1 }, { harness: "claude_code", count: 3 }] },
];

describe("import sessions", () => {
  it("counts only the picked projects' sessions", () => {
    expect(sessionsIn(projects, new Set(["/a", "/b"]))).toBe(26);
    expect(sessionsIn(projects, new Set(["/b"]))).toBe(4);
    expect(sessionsIn(projects, new Set())).toBe(0);
  });

  it("says the picked total as projects and sessions", () => {
    expect(totalOf(projects, new Set(["/a", "/b"]))).toBe("2 projects · 26 sessions");
    expect(totalOf(projects, new Set(["/b"]))).toBe("1 project · 4 sessions");
    expect(totalOf(projects, new Set())).toBe("0 projects · 0 sessions");
  });

  it("keeps an unpicked project unpicked across a scan, and picks a new one", () => {
    const after: ImportProject[] = [...projects, { path: "/c", name: "c", attached: false, agents: [{ harness: "pi", count: 1 }] }];
    expect(repick(after, new Set(["/a", "/b"]), new Set(["/a"]))).toEqual(new Set(["/a", "/c"]));
    expect(repick(projects.slice(1), new Set(["/a", "/b"]), new Set(["/a"]))).toEqual(new Set());
    expect(repick(projects, new Set(), new Set())).toEqual(new Set(["/a", "/b"]));
  });

  it("carries a pack from one machine to the other a chunk at a time", async () => {
    const pack = "abcdefghij";
    const calls: string[] = [];
    let received = "";
    const call = async <T,>(cmd: string, args: Record<string, unknown>, server: string): Promise<T> => {
      calls.push(`${server}:${cmd}`);
      switch (cmd) {
        case "import_known":
          return { dray: ["x"], imported: [] } as T;
        case "import_pack":
          expect(args).toEqual({ projects: ["/a"], onto: { dray: ["x"], imported: [] } });
          return { token: "t1", bytes: pack.length, sessions: 2 } as T;
        case "import_read":
          return pack.slice(args.offset as number, (args.offset as number) + 4) as T;
        case "import_receive":
          expect(args.offset).toBe(received.length);
          received += args.data as string;
          return received.length as T;
        case "import_unpack":
          return { imported: 2, projects: [], missing: [] } as T;
      }
      throw new Error(cmd);
    };
    const shares: number[] = [];
    const result = await carryImport("vps", "local", ["/a"], call, (s) => shares.push(s));
    expect(received).toBe(pack);
    expect(result.imported).toBe(2);
    expect(shares.at(-1)).toBe(1);
    expect(calls[0]).toBe("local:import_known");
    expect(calls[1]).toBe("vps:import_pack");
    expect(calls.filter((c) => c === "vps:import_read")).toHaveLength(3);
    expect(calls.at(-1)).toBe("local:import_unpack");
  });

  it("keeps a scan until it expires, and shares one still running", async () => {
    forgetScans();
    const calls: string[] = [];
    const call = async <T,>(cmd: string, _args: Record<string, unknown>, server: string): Promise<T> => {
      calls.push(`${server}:${cmd}`);
      return (cmd === "import_scan" ? projects : { dray: [], imported: [] }) as T;
    };
    const [one, two] = await Promise.all([scanPair("vps", "local", call), scanPair("vps", "local", call)]);
    expect(one).toBe(two);
    expect(calls).toEqual(["local:import_known", "vps:import_scan"]);
    expect(cachedScan("vps", "local")).toBe(projects);
    expect(cachedScan("local", "vps")).toBeNull();
    expect(cachedScan("vps", "local", Date.now() + IMPORT_CACHE_TTL_MS + 1)).toBeNull();
    expect(cachedScan("vps", "local")).toBeNull();
  });

  it("never keeps a scan begun before an import", async () => {
    forgetScans();
    let answer: (list: ImportProject[]) => void = () => {};
    const call = <T,>(cmd: string): Promise<T> =>
      cmd === "import_scan" ? new Promise<T>((r) => (answer = r as typeof answer)) : Promise.resolve({} as T);
    const scan = scanPair("local", "local", call);
    await Promise.resolve();
    forgetScans();
    answer(projects);
    expect(await scan).toBe(projects);
    expect(cachedScan("local", "local")).toBeNull();
  });
});
