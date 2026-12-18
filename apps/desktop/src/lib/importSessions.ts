import { useCallback, useEffect, useState } from "react";

import { invoke, LOCAL } from "@/lib/transport";
import type { Harness, ImportProject, ImportResult } from "@/types/events";

/// Every agent any of `projects` holds sessions from, in first-seen order.
export function agentsIn(projects: ImportProject[]): Harness[] {
  const out: Harness[] = [];
  for (const p of projects) for (const a of p.agents) if (!out.includes(a.harness)) out.push(a.harness);
  return out;
}

/// How many sessions importing the `picked` projects brings in.
export function sessionsIn(projects: ImportProject[], picked: ReadonlySet<string>): number {
  return projects.filter((p) => picked.has(p.path)).reduce((n, p) => n + p.agents.reduce((m, a) => m + a.count, 0), 0);
}

/// This machine's projects holding sessions from other agents not yet in
/// Dray, every one picked to start. `null` while the scan runs; an empty
/// list where there is nothing, or the server cannot scan.
export function useImportSessions() {
  const [projects, setProjects] = useState<ImportProject[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const scan = useCallback(async () => {
    const found = await invoke<ImportProject[]>("import_scan", {}, LOCAL).catch(() => []);
    setProjects(found);
    setPicked(new Set(found.map((p) => p.path)));
    return found;
  }, []);
  useEffect(() => {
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
    try {
      const result = await invoke<ImportResult>("import_sessions", { projects: paths }, LOCAL);
      await scan();
      return result.imported;
    } catch (e) {
      setError(String(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  return { projects, picked, toggle, run, busy, error };
}
