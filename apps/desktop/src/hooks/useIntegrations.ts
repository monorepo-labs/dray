import { invoke, listen } from "@/lib/transport";
import { useCallback, useEffect, useRef, useState } from "react";

import { forgetIssues } from "@/hooks/useIssues";
import { FINISHING_UPDATE, invokeIssues, putOnIssues } from "@/lib/issueServer";
import { carryGithub, connectedTrackers, trackersOnIssues } from "@/lib/issueTracker";
import { setRefused } from "@/lib/refusedTrackers";
import { openOrClosed, setTrackerPlugins, trackerName, trackersMoved } from "@/lib/trackerPlugins";
import type { IntegrationsView, IssueTracker } from "@/types/events";

const GITLAB_AGAIN = 5_000;

/// The connected issue trackers, and the writes that change them.
///
/// Lives in `App`: Settings, the issues page and the composer all read it, and
/// a second copy per surface is a second answer to "are we connected" free to
/// disagree with the first. `onOff` hears of a tracker taken off.
export function useIntegrations(enabled: boolean, onOff?: (tracker: IssueTracker) => void) {
  const [integrations, hold] = useState<IntegrationsView | null>(null);
  const [busy, setBusy] = useState(false);
  /// Why nothing could be read at all, until something is.
  const [failed, setFailed] = useState<string | null>(null);

  // The plugins go in the module store first, so whatever the state draws can
  // already ask one its name.
  const setIntegrations = useCallback((next: IntegrationsView) => {
    setTrackerPlugins(next.plugins ?? []);
    hold(next);
    setFailed(null);
  }, []);

  /// Moved by every write that lands, so a read asked before one can't put
  /// back what it changed.
  const writes = useRef(0);
  /// The newest read asked, and the newest drawn, so of two out at once the
  /// older landing last changes nothing.
  const reads = useRef(0);
  const drawn = useRef(0);

  const read = useCallback(async () => {
    const at = writes.current;
    const mine = ++reads.current;
    try {
      let next = await invoke<IntegrationsView>("get_integrations");
      // Before it is drawn, or a reader of GitHub issues met the first screen.
      if (carryGithub(next)) {
        next = await invoke<IntegrationsView>("set_issue_tracker", { tracker: "github", on: true }).catch(() => next);
      }
      if (writes.current !== at || mine < drawn.current) return;
      drawn.current = mine;
      setIntegrations(next);
    } catch (e) {
      console.error("[integrations]", e);
      if (mine > drawn.current) setFailed(String(e));
    }
  }, [setIntegrations]);

  useEffect(() => {
    if (!enabled) return;

    void read();
    // `dray plugin add` and `dray issue connect` land behind the app.
    const again = () => {
      forgetIssues();
      void read();
    };
    const off = listen("plugins_changed", again);
    const stopMoved = trackersMoved.subscribe(again);
    off.catch(() => {});

    return () => {
      stopMoved();
      void off.then((stop) => stop()).catch(() => {});
    };
  }, [enabled, read]);

  // glab's sign-ins take up to ten seconds to read where a host is out of
  // reach, and the server answers without them rather than hold the others.
  const gitlabReading = !!integrations?.gitlabReading;
  useEffect(() => {
    if (!enabled || !gitlabReading) return;
    const timer = setTimeout(() => void read(), GITLAB_AGAIN);
    return () => clearTimeout(timer);
  }, [enabled, gitlabReading, integrations, read]);

  /// Asks again whether `gh` is there and signed in, after the reader has gone
  /// and done something about it.
  ///
  /// **Two caches, and clearing one is not enough.** `binpath::gh` remembers an
  /// absent CLI and `issues::github` remembers a logged-out one, both for the
  /// life of the process — so without this, a `gh auth login` that worked left
  /// the connect pane exactly as it was until the app was relaunched, which is
  /// the one thing a pane asking for a sign-in cannot look like. `recheck_gh`
  /// throws the first away; re-reading the integrations is what the pane draws
  /// from; `forgetIssues` is what makes the list actually re-read, since every
  /// cached answer here was taken while signed out — the `not_connected`
  /// failure this pane was drawn from included.
  ///
  /// The same control serves both halves, deliberately: a missing `gh` and a
  /// logged-out one are one state on this surface (`NotConnected`), so a button
  /// that claimed to know which one it had just fixed would be guessing.
  ///
  /// Signed in, it goes on Issues, which is what was asked for.
  const recheck = useCallback(
    async (tracker: "github" | "gitlab"): Promise<string | null> => {
      setBusy(true);
      try {
        await invoke<boolean>("recheck_gh").catch(() => false);
        let next = await invoke<IntegrationsView>("get_integrations");
        for (let tries = 0; tracker === "gitlab" && next.gitlabReading && tries < 4; tries++) {
          await new Promise((again) => setTimeout(again, 3_000));
          next = await invoke<IntegrationsView>("get_integrations");
        }
        const signedIn = !!next[tracker];
        writes.current++;
        setIntegrations(signedIn ? await putOnIssues(tracker, next) : next);
        forgetIssues();
        // An older server doesn't say, rather than saying nobody is.
        if (next[tracker] === undefined) return FINISHING_UPDATE;
        return signedIn ? null : `Not signed in to ${trackerName(tracker)} yet.`;
      } catch (e) {
        return String(e);
      } finally {
        setBusy(false);
      }
    },
    [setIntegrations],
  );

  /// Connects a tracker, or lets go of one. Each answers why it failed, or
  /// `null`, for whichever row or dialog asked.
  const change = useCallback(
    async (command: string, args: Record<string, unknown>): Promise<string | null> => {
      setBusy(true);
      const asked = reads.current;
      try {
        const next = await invokeIssues<IntegrationsView>(command, args);
        writes.current++;
        setIntegrations(next);
        forgetIssues();
        // Something else moved while this was out, a plugin added say, and this
        // answer can be from before it.
        if (reads.current !== asked) void read();
        return null;
      } catch (e) {
        return String(e);
      } finally {
        setBusy(false);
      }
    },
    [setIntegrations, read],
  );
  /// Signs in to Linear or a plugin with what its fields ask for, checked by
  /// the tracker before any of it is kept.
  const connect = useCallback(
    async (id: IssueTracker, fields: Record<string, string>) => {
      const refused = await (id === "linear"
        ? change("connect_linear", { key: fields.key ?? "" })
        : change("connect_tracker", { id, fields }));
      if (refused === null) setRefused(id, false);
      return refused;
    },
    [change],
  );
  /// Puts GitHub or GitLab on Issues or takes it off, signed in either way.
  const setTracker = useCallback(
    (tracker: IssueTracker, on: boolean) => change("set_issue_tracker", { tracker, on }),
    [change],
  );
  /// Takes a tracker off Issues. GitHub and GitLab keep their sign-in, which
  /// the rest of Dray uses; the others' is forgotten.
  const disconnect = useCallback(
    async (id: IssueTracker) => {
      const refused = await (id === "linear"
        ? change("disconnect_linear", {})
        : openOrClosed(id)
          ? setTracker(id, false)
          : change("disconnect_tracker", { id }));
      if (refused === null) onOff?.(id);
      return refused;
    },
    [change, setTracker, onOff],
  );

  return {
    integrations,
    failed,
    read,
    /// What the composer's `#` menu can read.
    connected: connectedTrackers(integrations),
    /// What the Issues page lists.
    onIssues: trackersOnIssues(integrations),
    busy,
    connect,
    disconnect,
    setTracker,
    recheck,
  };
}

export type Integrations = ReturnType<typeof useIntegrations>;
