import { useCallback, useEffect, useRef, useState } from "react";
import { invoke, type ServerId } from "@/lib/transport";

import type { AgentAccounts, AuthOption, Harness } from "@/types/events";

/// The last good read per server and directory, for the life of the process. A failed
/// read writes nothing, so what is drawn is always something an agent said.
const lastRead = new Map<string, AgentAccounts[]>();
/// Which read each `lastRead` entry came from, numbered by when it was *issued*.
const cachedAt = new Map<string, number>();
let issuedSeq = 0;

/// Who each agent CLI is signed in as, and the two writes that move it.
///
/// Per-component state rather than the module store [useAgentAvailability]
/// keeps, and the difference is what the two answer. That one answers "is this
/// agent offerable", which cannot change while the app runs and is read by the
/// composer on every render; this one answers "who is it", which the reader is
/// on this page to *change* — so it is read every time the tab opens and
/// re-read after every write. The last answer per directory is kept in
/// `lastRead` and drawn meanwhile, so a second visit shows rows at once rather
/// than a spinner over four child processes; the read still runs and replaces
/// them.
///
/// It takes no `enabled` flag, unlike every other hook the settings page
/// reads: the dialog switches tab bodies rather than hiding them, so the one
/// component calling this exists only while its tab is on screen. Mounting is
/// the gate, and a flag beside it would be a second answer to the same
/// question.
///
/// `cwd` is the selected session's directory, and every probe runs there — a
/// CLI resolves its own config against the directory it is started in, so this
/// has to ask where the agent runs, and it is the directory the sign-in
/// terminal opens in too.
///
/// `server` is where every read and write goes, named outright: the writes
/// carry no path to route by, so left to the transport they went to this Mac
/// whatever server the rows were read from.
export function useAgentAccounts(cwd: string, server: ServerId) {
  const cacheKey = `${server}\n${cwd}`;
  const [agents, setAgents] = useState<AgentAccounts[] | null>(() => lastRead.get(cacheKey) ?? null);
  const [busy, setBusy] = useState(false);
  const [unread, setUnread] = useState<string | null>(null);
  // Why the last write was refused, apart from `unread`: every write reads the
  // rows again after it, and that read landing must not take the reason away.
  const [refused, setRefused] = useState<string | null>(null);

  // Which read owns the rows. `cwd` can move under a mounted tab, and four
  // child processes take long enough that the read it started can land *after*
  // the one that replaced it — which would draw one directory's accounts under
  // another's, and clear `busy` while the live probe is still running.
  const generation = useRef(0);

  const load = useCallback(async () => {
    const mine = ++generation.current;
    const issued = ++issuedSeq;
    setBusy(true);
    try {
      const next = await invoke<AgentAccounts[]>("agent_accounts", { cwd }, server);
      // Newest-issued wins, across mounts: the per-hook `generation` cannot see
      // a read left running by a tab that has since unmounted.
      if ((cachedAt.get(cacheKey) ?? 0) < issued) {
        lastRead.set(cacheKey, next);
        cachedAt.set(cacheKey, issued);
      }
      if (mine !== generation.current) return;
      setAgents(next);
      // A read that worked describes the page now, so whatever failed before it
      // no longer does — and the sentence is the only thing that would still be
      // claiming otherwise.
      setUnread(null);
    } catch (err) {
      // The list is kept: a failed refresh must not blank rows that were read
      // a moment ago and are still true. Same reading the PR marks cache takes
      // of a failed `gh`.
      if (mine === generation.current) setUnread(String(err));
    } finally {
      if (mine === generation.current) setBusy(false);
    }
  }, [cwd, server, cacheKey]);

  // A moved `cwd` draws that directory's last answer, or waits — never the
  // previous directory's rows under the new one.
  useEffect(() => {
    setAgents(lastRead.get(cacheKey) ?? null);
    setRefused(null);
    void load();
  }, [cacheKey, load]);

  const refresh = useCallback(() => {
    setRefused(null);
    return load();
  }, [load]);

  /// Saves a pasted key into the agent's own store.
  ///
  /// Only the key routes reach Rust at all — every other method is a command
  /// the reader runs themselves, so there is nothing here to invoke for it, and
  /// Refresh is how the page learns a terminal sign-in landed.
  ///
  /// Answers whether it took, so the form closes only on success and a refused
  /// key stays in the field: a key refused as truncated is one paste away from
  /// being right, and clearing it takes that away.
  const addAccount = useCallback(
    async (
      harness: Harness,
      provider: string | null,
      auth: string,
      key: string | null,
    ): Promise<boolean> => {
      setRefused(null);
      setBusy(true);
      let took = true;
      try {
        await invoke("add_agent_account", { harness, provider, auth, key }, server);
      } catch (err) {
        setRefused(String(err));
        took = false;
      } finally {
        setBusy(false);
      }
      // After the flag is settled either way: a refused write still wants the
      // rows re-read, since the CLI may have cleared what was there first.
      await load();
      return took;
    },
    [load, server],
  );

  const signOut = useCallback(
    async (harness: Harness, provider: string | null) => {
      setRefused(null);
      setBusy(true);
      try {
        await invoke("sign_out_agent", { harness, provider }, server);
      } catch (err) {
        setRefused(String(err));
      } finally {
        setBusy(false);
      }
      await load();
    },
    [load, server],
  );

  return {
    agents,
    busy,
    error: refused ?? unread,
    refresh,
    /// The rows again on the window's return, which answers no refusal: the
    /// reader may have left only to copy the key whole.
    reread: load,
    addAccount,
    signOut,
  };
}

/// The ways into one agent, or one of its providers.
///
/// Asked of Rust rather than derived here, because the same list is what
/// `add_account` checks against — a second copy in the frontend could offer a
/// route the backend then refuses, which is a control that looks fine and does
/// nothing.
export function useAuthOptions(harness: Harness | null, provider: string | null, server: ServerId) {
  const [options, setOptions] = useState<AuthOption[]>([]);

  useEffect(() => {
    if (!harness) {
      setOptions([]);
      return;
    }

    let live = true;
    invoke<AuthOption[]>("agent_auth_options", { harness, provider }, server)
      .then((next) => live && setOptions(next))
      .catch(() => live && setOptions([]));

    return () => {
      live = false;
    };
  }, [harness, provider, server]);

  return options;
}
