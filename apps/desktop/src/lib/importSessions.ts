import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { serverName, useServers } from "@/lib/servers";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type { ImportProject, ImportResult, ServerKind } from "@/types/events";

/// How many sessions importing the `picked` projects brings in.
export function sessionsIn(projects: ImportProject[], picked: ReadonlySet<string>): number {
  return projects.filter((p) => picked.has(p.path)).reduce((n, p) => n + p.agents.reduce((m, a) => m + a.count, 0), 0);
}

export const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/// "3 projects · 43 sessions" for the `picked` ones.
export function totalOf(projects: ImportProject[], picked: ReadonlySet<string>): string {
  const n = projects.filter((p) => picked.has(p.path)).length;
  return `${plural(n, "project")} · ${plural(sessionsIn(projects, picked), "session")}`;
}

/// The picks after a scan: a project listed before keeps the reader's pick,
/// one new to the list comes picked (#2324).
export function repick(found: ImportProject[], seen: ReadonlySet<string>, picked: ReadonlySet<string>): Set<string> {
  return new Set(found.filter((p) => !seen.has(p.path) || picked.has(p.path)).map((p) => p.path));
}

type Call = <T>(cmd: string, args: Record<string, unknown>, server: ServerId) => Promise<T>;

/// What another machine needs to leave out when scanning for `onto`: an
/// opaque list of ids, read from `onto` and handed to `from` unread.
type Known = unknown;

/// Moves the sessions `from` offers in `projects` onto `onto`, another
/// machine: `from` packs their files, this app carries the pack across a
/// chunk at a time, and `onto` imports it. `progress` hears the share sent.
export async function carryImport(
  from: ServerId,
  onto: ServerId,
  projects: string[],
  call: Call = invoke,
  progress: (share: number) => void = () => {},
): Promise<ImportResult> {
  const known = await call<Known>("import_known", {}, onto);
  const pack = await call<{ token: string; bytes: number }>("import_pack", { projects, onto: known }, from);
  let offset = 0;
  do {
    const data = await call<string>("import_read", { token: pack.token, offset }, from);
    offset = await call<number>("import_receive", { token: pack.token, offset, data }, onto);
    progress(pack.bytes ? offset / pack.bytes : 1);
    // An empty chunk is the end, whatever the size said.
    if (!data) break;
  } while (offset < pack.bytes);
  return call<ImportResult>("import_unpack", { token: pack.token }, onto);
}

/// The projects on `from` holding sessions from other agents not yet in Dray
/// on `onto`, every one picked to start. `null` while the scan runs; an empty
/// list where there is nothing, or the server cannot scan. A scan again on
/// the same pair keeps what the reader unpicked.
export function useImportSessions(from: ServerId = LOCAL, onto: ServerId = from) {
  const [projects, setProjects] = useState<ImportProject[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [missing, setMissing] = useState<string[]>([]);
  const seen = useRef<ReadonlySet<string>>(new Set());

  const scan = useCallback(async () => {
    const found = await (async () => {
      if (from === onto) return invoke<ImportProject[]>("import_scan", {}, from);
      const known = await invoke<Known>("import_known", {}, onto);
      return invoke<ImportProject[]>("import_scan", { onto: known }, from);
    })()
      // A server or demo with no import answers something else, or nothing.
      .then((list) => (Array.isArray(list) ? list : []))
      .catch(() => [] as ImportProject[]);
    const before = seen.current;
    seen.current = new Set(found.map((p) => p.path));
    setProjects(found);
    setPicked((prev) => repick(found, before, prev));
    return found;
  }, [from, onto]);
  useEffect(() => {
    setProjects(null);
    seen.current = new Set();
    setMissing([]);
    setError(null);
    void scan();
  }, [scan]);

  const toggle = (path: string) =>
    setPicked((prev) => {
      const next = new Set(prev);
      if (!next.delete(path)) next.add(path);
      return next;
    });

  /// Imports the picked projects' sessions, then scans again so what came in
  /// is no longer offered. Answers how many came in, or null on failure.
  const run = async (): Promise<number | null> => {
    if (busy || !projects) return null;
    const paths = projects.filter((p) => picked.has(p.path)).map((p) => p.path);
    if (!paths.length) return 0;
    setBusy(true);
    setError(null);
    setMissing([]);
    try {
      const result =
        from === onto
          ? await invoke<ImportResult>("import_sessions", { projects: paths }, from)
          : await carryImport(from, onto, paths);
      setMissing(result.missing ?? []);
      await scan();
      return result.imported;
    } catch (e) {
      setError(String(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  return { projects, picked, toggle, run, busy, error, missing };
}

export type ImportMachine = {
  id: ServerId;
  name: string;
  kind: ServerKind | null;
  /// What it holds to import: `null` while scanning, `"old"` where its server
  /// predates importing.
  found: { projects: number; sessions: number } | "old" | null;
};

/// This machine and every connected server, each with what it holds to
/// import onto `onto`, so a row agrees with the projects listed under it. A
/// Dray Cloud task's machine is left out: it holds one task, Dray's.
export function useImportMachines(onto: ServerId) {
  const servers = useServers();
  const ids = useMemo(
    () => [LOCAL, ...servers.filter((s) => s.status === "connected" && !(s.cloud && !s.cloudBot)).map((s) => s.id)],
    [servers],
  );
  const key = ids.join("\n");
  const [found, setFound] = useState<Record<ServerId, ImportMachine["found"]>>({});
  const [round, setRound] = useState(0);
  useEffect(() => {
    let live = true;
    const known = invoke<Known>("import_known", {}, onto).catch(() => null);
    for (const id of key.split("\n")) {
      (id === onto ? Promise.resolve(null) : known)
        .then((k) => invoke<ImportProject[]>("import_scan", k ? { onto: k } : {}, id))
        .then((list) => (Array.isArray(list) ? list : []))
        .then((list) => ({ projects: list.length, sessions: sessionsIn(list, new Set(list.map((p) => p.path))) }))
        .catch((e) => (/unknown command/.test(String(e)) ? ("old" as const) : { projects: 0, sessions: 0 }))
        .then((f) => live && setFound((was) => ({ ...was, [id]: f })));
    }
    return () => {
      live = false;
    };
  }, [key, round, onto]);
  const machines: ImportMachine[] = ids.map((id) => ({
    id,
    name: serverName(id),
    kind: servers.find((s) => s.id === id)?.kind ?? null,
    found: found[id] ?? null,
  }));
  return { machines, rescan: () => setRound((n) => n + 1) };
}
