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

/// How long a scan's answer is shown on coming back to Import, while a fresh
/// scan runs behind it. Older than this, the page waits on the scan again.
export const IMPORT_CACHE_TTL_MS = 10 * 60_000;

const pairKey = (from: ServerId, onto: ServerId) => `${from}\n${onto}`;

/// The last scan of each From and Onto pair, kept across visits.
const scans = new Map<string, { at: number; projects: ImportProject[] }>();
/// The reader's picks on each pair: the list they were made on, and what was
/// picked in it. Kept beside `scans`, never refreshing its age.
const picks = new Map<string, { seen: ReadonlySet<string>; picked: Set<string> }>();
/// Scans still running, so the page's two hooks asking for one pair share it.
const running = new Map<string, Promise<ImportProject[]>>();
/// Moves on every import, so a scan begun before one is never kept after it.
let generation = 0;

/// The pair's kept scan, or null where there is none or it has expired.
export function cachedScan(from: ServerId, onto: ServerId, now = Date.now()): ImportProject[] | null {
  const key = pairKey(from, onto);
  const hit = scans.get(key);
  if (!hit) return null;
  if (now - hit.at <= IMPORT_CACHE_TTL_MS) return hit.projects;
  scans.delete(key);
  picks.delete(key);
  return null;
}

/// Forgets every kept scan, after an import: what came in must not be offered
/// again, on this pair or any other landing on the same machine. Picks stay.
export function forgetScans() {
  generation++;
  scans.clear();
  running.clear();
}

/// Scans `from` for what importing onto `onto` would bring and keeps the
/// answer. Throws where either machine cannot answer.
export function scanPair(from: ServerId, onto: ServerId, call: Call = invoke): Promise<ImportProject[]> {
  const key = pairKey(from, onto);
  const inFlight = running.get(key);
  if (inFlight) return inFlight;
  const started = generation;
  const scan = (async () => {
    const args = from === onto ? {} : { onto: await call<Known>("import_known", {}, onto) };
    const list = await call<ImportProject[]>("import_scan", args, from);
    // A server or demo with no import answers something else, or nothing.
    const found = Array.isArray(list) ? list : [];
    if (started === generation) scans.set(key, { at: Date.now(), projects: found });
    return found;
  })().finally(() => {
    if (running.get(key) === scan) running.delete(key);
  });
  running.set(key, scan);
  return scan;
}

/// The picks on `found`, a list just shown for the pair, by [`repick`]
/// against the last list the reader picked on.
function settlePicks(from: ServerId, onto: ServerId, found: ImportProject[]): Set<string> {
  const key = pairKey(from, onto);
  const was = picks.get(key);
  const picked = repick(found, was?.seen ?? new Set(), was?.picked ?? new Set());
  picks.set(key, { seen: new Set(found.map((p) => p.path)), picked });
  return picked;
}

/// The projects on `from` holding sessions from other agents not yet in Dray
/// on `onto`, every one picked to start. A kept scan is shown at once while a
/// fresh one runs (`scanning`); `null` only while the first one runs. An empty
/// list where there is nothing, or the server cannot scan. A scan again on the
/// same pair keeps what the reader unpicked.
export function useImportSessions(from: ServerId = LOCAL, onto: ServerId = from) {
  const [projects, setProjects] = useState<ImportProject[] | null>(() => cachedScan(from, onto));
  const [picked, setPicked] = useState<Set<string>>(() => {
    const hit = cachedScan(from, onto);
    return hit ? settlePicks(from, onto, hit) : new Set();
  });
  const [scanning, setScanning] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [missing, setMissing] = useState<string[]>([]);
  // Which scan is this pair's newest, so one for a pair left behind lands in
  // the cache alone.
  const round = useRef(0);

  const scan = useCallback(async () => {
    const mine = ++round.current;
    setScanning(true);
    const found = await scanPair(from, onto).catch(() => null);
    if (mine === round.current) {
      setScanning(false);
      if (found) {
        setProjects(found);
        setPicked(settlePicks(from, onto, found));
      } else {
        // A failed refresh leaves a kept list standing.
        setProjects((shown) => shown ?? []);
      }
    }
    return found ?? [];
  }, [from, onto]);
  useEffect(() => {
    const hit = cachedScan(from, onto);
    setProjects(hit);
    setPicked(hit ? settlePicks(from, onto, hit) : new Set());
    setMissing([]);
    setError(null);
    void scan();
    return () => {
      round.current++;
    };
  }, [scan, from, onto]);

  const toggle = (path: string) => {
    const next = new Set(picked);
    if (!next.delete(path)) next.add(path);
    picks.set(pairKey(from, onto), { seen: new Set((projects ?? []).map((p) => p.path)), picked: next });
    setPicked(next);
  };

  /// Imports the picked projects' sessions, then scans again so what came in
  /// is no longer offered. The server scans afresh to import, so a session
  /// gone since the list was drawn is skipped and the rest still come in.
  /// Answers how many came in, or null on failure.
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
      forgetScans();
      await scan();
      return result.imported;
    } catch (e) {
      setError(String(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  return { projects, picked, toggle, run, busy, scanning, error, missing };
}

export type ImportMachine = {
  id: ServerId;
  name: string;
  kind: ServerKind | null;
  /// What it holds to import: `null` while scanning, `"old"` where its server
  /// predates importing.
  found: { projects: number; sessions: number } | "old" | null;
};

/// What a scan found, as a machine's row counts it.
function countOf(list: ImportProject[]): { projects: number; sessions: number } {
  return { projects: list.length, sessions: sessionsIn(list, new Set(list.map((p) => p.path))) };
}

/// This machine and every connected server, each with what it holds to
/// import onto `onto`, so a row agrees with the projects listed under it. A
/// Dray Cloud task's machine is left out: it holds one task, Dray's. Kept
/// scans count at once; `refreshing` while any fresh one runs.
export function useImportMachines(onto: ServerId) {
  const servers = useServers();
  const ids = useMemo(
    () => [LOCAL, ...servers.filter((s) => s.status === "connected" && !(s.cloud && !s.cloudBot)).map((s) => s.id)],
    [servers],
  );
  const key = ids.join("\n");
  const kept = (id: ServerId) => {
    const hit = cachedScan(id, onto);
    return hit ? countOf(hit) : null;
  };
  const [found, setFound] = useState<Record<ServerId, ImportMachine["found"]>>(() =>
    Object.fromEntries(ids.map((id) => [id, kept(id)])),
  );
  const [waiting, setWaiting] = useState(0);
  const [round, setRound] = useState(0);
  const ontoWas = useRef(onto);
  useEffect(() => {
    let live = true;
    // A rescan keeps the counts on screen; another Onto drops them, since
    // they counted against a machine no longer picked.
    const same = ontoWas.current === onto;
    ontoWas.current = onto;
    const list = key.split("\n");
    setFound((was) => Object.fromEntries(list.map((id) => [id, kept(id) ?? (same ? (was[id] ?? null) : null)])));
    setWaiting(list.length);
    for (const id of list) {
      scanPair(id, onto)
        .then(countOf)
        .catch((e) => (/unknown command/.test(String(e)) ? ("old" as const) : { projects: 0, sessions: 0 }))
        .then((f) => {
          if (!live) return;
          setFound((was) => ({ ...was, [id]: f }));
          setWaiting((n) => n - 1);
        });
    }
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, round, onto]);
  const machines: ImportMachine[] = ids.map((id) => ({
    id,
    name: serverName(id),
    kind: servers.find((s) => s.id === id)?.kind ?? null,
    found: found[id] ?? null,
  }));
  return { machines, refreshing: waiting > 0, rescan: () => setRound((n) => n + 1) };
}
