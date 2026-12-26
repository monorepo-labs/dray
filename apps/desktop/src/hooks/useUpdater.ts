import { useCallback, useEffect, useRef, useState } from "react";

import { onFocusChange } from "@/lib/focus";
import { invoke, listen, LOCAL, serverOfSession, type ServerId } from "@/lib/transport";

import { tellServers } from "@/hooks/useAgentUpdates";
import { useLocalStorage } from "@/hooks/useLocalStorage";
import type { InstallError, SessionStatus, UpdateChannel, UpdateStatus } from "@/types/events";

// A release should reach a window left open within the hour, and a check that
// finds nothing is one small manifest read.
const CHECK_INTERVAL_MS = 60 * 60 * 1000;

// Coming back to the window is when an update is most worth finding, but
// flicking between apps must not turn into a check per switch.
const FOCUS_GAP_MS = 15 * 60 * 1000;

/// Whether regaining focus should check again, given when the last check
/// started. `null` is no check yet, which only the launch check can leave.
export function dueOnFocus(lastCheckAt: number | null, now: number): boolean {
  return lastCheckAt === null || now - lastCheckAt > FOCUS_GAP_MS;
}

// Long enough to read, short enough that an answer to a question already asked
// doesn't settle in as a second permanent row.
const VERDICT_MS = 4000;

/// What something the reader asked for is doing.
///
/// The scheduled check has no such state and wants none — it stays silent
/// unless it found something, because nobody asked it. The menu item is a
/// question, so it is answered either way, including when the answer is that
/// nothing happened.
///
/// The two install failures ride here rather than on a prop of their own, since
/// the footer has one line to say things in either way. They are the verdicts
/// that do not retire themselves — both leave the reader with something to do,
/// where a check that found nothing leaves them with nothing.
export type ManualCheck =
  | "idle"
  | "checking"
  | "up_to_date"
  | "failed"
  | "install_failed"
  | "relaunch_failed";

/// The sentence a failed install has to say, or `null` for every other state.
///
/// Shared, because the sidebar row and the Settings row draw the same verdict
/// and a reader who pressed the button in Settings must not have to find the
/// sidebar behind the dialog to learn what happened.
///
/// The two sentences name different cures on purpose: the first is a swap that
/// did not complete, so the button beside it is the answer; the second is an
/// update that landed and did not come up, where only opening it again
/// finishes. Neither promises what the tree looks like — see `InstallError`.
export function updateFailure(manual: ManualCheck): string | null {
  if (manual === "install_failed") return "Couldn't install the update.";
  if (manual === "relaunch_failed")
    return "Update installed. Quit and open Dray again.";
  return null;
}

/// Whether Restart to update must wait: a turn running on this machine's own
/// server. A turn on a remote server or sandbox keeps running whatever this app
/// does, so it never holds the button.
///
/// The turn alone, never outstanding background tasks: a `local_bash` task
/// never ends, so a session running a dev server blocked the update for the
/// rest of its life with nothing saying why. Same reading Stop and fork take.
export function localTurnRunning(
  statusBySession: Record<string, SessionStatus>,
  serverOf: (sessionId: string) => ServerId = serverOfSession,
): boolean {
  return Object.entries(statusBySession).some(([id, s]) => s === "in_progress" && serverOf(id) === LOCAL);
}

/// What a check that failed leaves on screen: a download cut off part way goes,
/// since nothing moves its bar any more and Settings' button waits behind it.
/// An update already downloaded stays on offer.
export function afterFailedCheck(status: UpdateStatus | null): UpdateStatus | null {
  return status?.state === "downloading" ? null : status;
}

/// Checks for an update on launch, hourly, and on the window regaining focus
/// after 15 minutes without one, and holds what the backend reports back.
///
/// `null` is the resting state and covers every failure: a check that can't
/// reach the manifest emits nothing, so no network is silent rather than an
/// error the reader can do nothing about.
///
/// The channel is held here and handed *out*, rather than read a second time by
/// the settings row that writes it. `useLocalStorage` is per-component, so a
/// second copy would set its own value while this one kept the old — and since
/// `channel` is what re-arms the effect below, the change would take on the
/// next launch and not before. The same trap `useTheme` became a module store
/// to escape; one owner and a prop is enough for two surfaces.
export function useUpdater() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [manual, setManual] = useState<ManualCheck>("idle");
  const [channel, setChannel] = useLocalStorage<UpdateChannel>(
    "ade.updateChannel",
    "stable",
  );

  // Read inside the check's own promise, which resolves long after the closure
  // that started it was made — on a run that finds something, only once the
  // whole bundle has downloaded.
  const statusRef = useRef(status);
  statusRef.current = status;

  // A check runs the download too, so a second one overlapping the first would
  // fetch the same bundle twice. StrictMode's double effect makes that the
  // normal case in dev rather than a race worth waving at.
  const inFlight = useRef(false);

  // When the last check started, failed ones included: offline, a focus check
  // per window switch would only fail again sooner.
  const lastCheckAt = useRef<number | null>(null);

  // Read at invoke time rather than closed over: a check's `finally` may fire
  // under a later effect generation, and it needs the channel picked *now* to
  // know whether the one it just asked about has gone stale.
  const channelRef = useRef(channel);
  channelRef.current = channel;

  // The check itself is built inside the effect, so a caller outside reaches it
  // through a ref rather than the effect being pulled apart to expose it.
  const checkRef = useRef<(byHand?: boolean) => void>(() => {});

  useEffect(() => {
    const unlisten = listen<UpdateStatus>("update_status", (event) => {
      setStatus(event.payload);
    });

    // A check still running is its own answer — so the guard returns before
    // `manual` is touched, rather than leaving it stuck on "checking" for a run
    // that never started. A bundle already downloaded is no reason to stop:
    // the backend judges the manifest against that bundle, so a release newer
    // than it is still found and replaces it, and the same one is not fetched
    // again.
    const check = (byHand = false) => {
      if (inFlight.current) return;
      inFlight.current = true;
      lastCheckAt.current = Date.now();
      const used = channelRef.current;
      if (byHand) setManual("checking");
      void invoke("check_update", { channel: used })
        .then(() => {
          if (!byHand) return;
          // The command emits nothing and still resolves when there is nothing
          // newer, so a status that never arrived is the whole of the signal.
          setManual(statusRef.current ? "idle" : "up_to_date");
        })
        .catch((e) => {
          console.warn("[update check]", e);
          setStatus(afterFailedCheck);
          // Silence is right for the scheduled check — being offline is not
          // something the reader can act on — but this one was asked for, and
          // an unanswered question reads as a broken menu item.
          if (byHand) setManual("failed");
        })
        .finally(() => {
          inFlight.current = false;
          // A channel flipped mid-check was swallowed by the guard above —
          // the re-armed effect's own check() found this one still out and
          // returned — so the answer that just settled is for the wrong
          // manifest. Ask again for the one picked now; reading the ref makes
          // this correct even though `check` belongs to an older effect.
          if (channelRef.current !== used) check();
        });
    };

    checkRef.current = check;
    check();
    const timer = setInterval(() => check(), CHECK_INTERVAL_MS);
    const unlistenMenu = listen("check_update_requested", () => check(true));
    const unlistenFocus = onFocusChange((focused) => {
      if (focused && dueOnFocus(lastCheckAt.current, Date.now())) check();
    });

    return () => {
      void unlisten.then((f) => f());
      void unlistenMenu.then((f) => f());
      unlistenFocus();
      clearInterval(timer);
    };
  }, [channel]);

  // The servers' sandbox bases follow this app's channel.
  useEffect(() => tellServers(), [channel]);

  // Both verdicts retire themselves. Neither is a state the app should still be
  // in when the reader next looks at the sidebar.
  useEffect(() => {
    if (manual !== "up_to_date" && manual !== "failed") return;
    const timer = setTimeout(() => setManual("idle"), VERDICT_MS);
    return () => clearTimeout(timer);
  }, [manual]);

  // The backend launches the new bundle and *then* asks to exit, so a rejection
  // here is a real answer rather than the silence a diverging call left behind.
  // Resolving usually means the process is about to die, and the state written
  // on that path is never painted.
  //
  // The stage is read off the error's own tag, never its message. An unshaped
  // rejection — the IPC itself failing — reads as `install`, the safe half:
  // claiming a swap that never happened sends the reader to quit for nothing,
  // where the other way round costs one press of a button that then works.
  const install = useCallback(() => {
    setManual("idle");
    return invoke("install_update").catch((e: unknown) => {
      console.error("[update install]", e);
      const stage = (e as InstallError | null)?.stage;
      setManual(stage === "relaunch" ? "relaunch_failed" : "install_failed");
    });
  }, []);

  // Same path the menu item takes, so a check asked for in Settings and one
  // asked for from the menu bar are one thing with one in-flight guard.
  const checkNow = useCallback(() => checkRef.current(true), []);

  // Changing the channel re-arms the effect above, so the new manifest is
  // checked the moment the switch moves — or, when a check is mid-flight, the
  // moment it settles (its `finally` re-asks for the channel picked now). A
  // bundle already downloaded is kept unless the new channel offers something
  // newer than it.
  return { status, manual, install, checkNow, channel, setChannel };
}
