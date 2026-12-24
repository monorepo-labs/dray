import { useCallback, useEffect, useRef, useState } from "react";

import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";

import { IS_MAC, IS_WINDOWS } from "@/lib/platform";
import { useServers } from "@/lib/servers";
import { playDictationSound } from "@/lib/sound";
import type { DownloadProgress, ServerInfo, TranscribeOutcome, TranscriptionStatus } from "@/types/events";

/// How far each in-flight download has got, keyed by model id. One carrying an
/// `error` is over, and stays until the next try so its row can say why.
export type Downloads = Record<string, { received: number; total: number; error?: string }>;

/// One machine's transcription, as last read: its status, or why it could not
/// be read. `null` while the first read is out.
export type MachineStatus = { status: TranscriptionStatus } | { error: string } | null;

/// The servers Settings can manage models on: connected, and able to run one.
/// A Dray Cloud machine is the reader's for one task, never a place to keep
/// several hundred megabytes of weights.
export function transcriptionServers(servers: ServerInfo[]): ServerInfo[] {
  return servers.filter((s) => s.transcription && s.status === "connected" && !s.cloud);
}

/// What a server older than its transcription commands answers to them.
export const tooOld = (error: string) => error.startsWith("unknown command");

/// Drops `modelId` from one machine's downloads.
function without(all: Record<ServerId, Downloads>, server: ServerId, modelId: string): Record<ServerId, Downloads> {
  const { [modelId]: _gone, ...rest } = all[server] ?? {};
  return { ...all, [server]: rest };
}

/// Reads and writes everything the transcription tab needs, on this machine
/// and on every connected server that can transcribe.
///
/// `active` gates the read the same way the changes panel's does: the settings
/// dialog switches bodies rather than hiding them, but the tab is still mounted
/// while another one is on screen, and enumerating audio devices is a real
/// syscall not worth making until somebody is looking.
export function useTranscriptionSettings(active: boolean) {
  const servers = transcriptionServers(useServers());
  const serverIds = servers.map((s) => s.id).join(",");
  const [machines, setMachines] = useState<Record<ServerId, MachineStatus>>({});
  const [downloads, setDownloads] = useState<Record<ServerId, Downloads>>({});

  const refresh = useCallback(async (server: ServerId) => {
    try {
      // Explicit, so This Mac's read is the app's own: its microphones and its
      // "Transcribe on", which the server beside it knows nothing of.
      const status = await invoke<TranscriptionStatus>("transcription_status", {}, server);
      setMachines((prev) => ({ ...prev, [server]: { status } }));
      // A download this window never started — `dray transcription download`
      // over SSH, or before Settings last closed — draws its bar too.
      setDownloads((prev) => {
        const mine = { ...(prev[server] ?? {}) };
        for (const d of status.downloads) {
          if (!mine[d.modelId] || mine[d.modelId].error) mine[d.modelId] = { received: d.received, total: d.total };
        }
        for (const id of Object.keys(mine)) {
          if (status.installed.includes(id)) delete mine[id];
        }
        return { ...prev, [server]: mine };
      });
    } catch (e) {
      console.error(`could not read transcription settings on ${server}`, e);
      setMachines((prev) => ({ ...prev, [server]: { error: String(e) } }));
    }
  }, []);

  useEffect(() => {
    if (!active) return;
    void refresh(LOCAL);
    for (const id of serverIds ? serverIds.split(",") : []) void refresh(id);
  }, [active, refresh, serverIds]);

  // Registered once and never gated on `active`: a download outlives the dialog
  // that started it, and progress arriving while settings are closed still has
  // to be there when they reopen. Every server's arrives here, tagged.
  useEffect(() => {
    const unlisten = listen<DownloadProgress>("transcription_download_progress", (e) => {
      const { modelId, received, total, error, cancelled } = e.payload;
      const server = e.server;

      setDownloads((prev) => {
        // A finished or cancelled download stops being an entry rather
        // than becoming a completed one — the row reads its state from
        // `installed`, and a lingering 100% bar would sit over a model that is
        // already downloaded.
        //
        // `cancelled` is carried rather than inferred: a cancel is over without
        // being complete, so its closing event counts as *less* than total and
        // was read here as ordinary progress — putting the row back at 0% and
        // stuck offering Cancel for a task that had already gone.
        if (!error && (cancelled || received >= total)) return without(prev, server, modelId);

        const at = error ? { received, total, error } : { received, total };
        return { ...prev, [server]: { ...(prev[server] ?? {}), [modelId]: at } };
      });

      if (error) console.error(`downloading ${modelId} on ${server} failed`, error);
      if (received >= total) void refresh(server);
    });
    // `dray transcription rm|use`, which no click here saw.
    const unlistenChanged = listen("transcription_changed", (e) => void refresh(e.server));

    return () => {
      void unlisten.then((f) => f());
      void unlistenChanged.then((f) => f());
    };
  }, [refresh]);

  const download = useCallback(
    async (server: ServerId, modelId: string) => {
      // Seeded before the first progress event so the row switches to a bar on
      // the click rather than after the first chunk, which on a slow link is
      // seconds of a button that looks like it did nothing.
      setDownloads((prev) => ({ ...prev, [server]: { ...(prev[server] ?? {}), [modelId]: { received: 0, total: 1 } } }));

      try {
        await invoke("download_transcription_model", { modelId }, server);
      } catch (e) {
        console.error("download failed", e);
        const failed = { received: 0, total: 1, error: String(e) };
        setDownloads((prev) => ({ ...prev, [server]: { ...(prev[server] ?? {}), [modelId]: failed } }));
      }

      await refresh(server);
    },
    [refresh],
  );

  /// Calls off a download in flight.
  ///
  /// The entry is dropped here rather than waiting for the backend's closing
  /// event, so the row goes back to offering Download on the click. The backend
  /// stops between chunks and deletes its partial file, which can be a moment
  /// on a fast link.
  const cancelDownload = useCallback(async (server: ServerId, modelId: string) => {
    setDownloads((prev) => without(prev, server, modelId));

    await invoke("cancel_transcription_download", { modelId }, server).catch((e) =>
      console.error("could not cancel download", e),
    );
  }, []);

  const remove = useCallback(
    async (server: ServerId, modelId: string) => {
      await invoke("delete_transcription_model", { modelId }, server);
      await refresh(server);
    },
    [refresh],
  );

  const selectModel = useCallback(
    async (server: ServerId, modelId: string | null) => {
      await invoke("select_transcription_model", { modelId }, server);
      await refresh(server);
    },
    [refresh],
  );

  const selectDevice = useCallback(
    async (device: string | null) => {
      await invoke("select_transcription_device", { device }, LOCAL);
      await refresh(LOCAL);
    },
    [refresh],
  );

  const setMute = useCallback(
    async (mute: boolean) => {
      await invoke("set_transcription_mute", { mute }, LOCAL);
      await refresh(LOCAL);
    },
    [refresh],
  );

  const setTranscribeOn = useCallback(
    async (server: ServerId) => {
      await invoke("set_transcribe_on", { server: server === LOCAL ? null : server }, LOCAL);
      await refresh(LOCAL);
    },
    [refresh],
  );

  return {
    servers,
    machines,
    downloads,
    refresh,
    download,
    cancelDownload,
    remove,
    selectModel,
    selectDevice,
    setMute,
    setTranscribeOn,
  };
}

export type TranscriptionSettingsState = ReturnType<typeof useTranscriptionSettings>;

export type RecorderState = "idle" | "recording" | "transcribing";

/// How often the visualizer asks for a new level.
///
/// ~20fps. The bars are eight blunt rectangles, so a faster poll buys no
/// smoothness and spends an IPC round trip per frame to say so.
const LEVEL_MS = 50;

/// How long a first Esc keeps the discard armed before it settles back.
const DISARM_MS = 3000;

/// Drives one press of the mic button.
///
/// Every way this can fail to produce words is a *message*, not a silent
/// nothing. The first build returned an empty string for all of them, and a
/// denied microphone — which macOS answers with silence rather than an error —
/// was indistinguishable from a model that did not work.
export function useRecorder<T>({
  target,
  onText,
  onReplace,
  onNeedsModel,
  onMessage,
  readDraft,
  onDraftWrite,
}: {
  /// Where the words should land, read **at the moment recording starts**.
  ///
  /// Pinned rather than read at the end, because a recording outlives the
  /// screen it was started on: the reader can talk, switch sessions, and have
  /// the transcript arrive somewhere else entirely. Handing the live value to
  /// `onText` filed the words under whichever session happened to be selected
  /// when the model finished — words spoken about one task landing in another's
  /// draft, silently.
  target: T;
  onText: (text: string, target: T) => void;
  /// Transcribe again's answer: `next` in place of the `old` words it gave.
  onReplace: (old: string, next: string, target: T) => void;
  onNeedsModel: () => void;
  /// Something the reader has to be told. `null` clears it.
  onMessage: (message: string | null) => void;
  /// A target's draft, and word of any draft changing: an emptied or sent
  /// draft lets its kept recording go.
  readDraft: (target: T) => string;
  onDraftWrite: (listener: () => void) => () => void;
}) {
  const [state, setState] = useState<RecorderState>("idle");
  /// Loudest sample in the last window, 0–1. Drives the bars.
  const [level, setLevel] = useState(0);
  /// When the microphone opened, for the timer beside the recording light.
  const [startedAt, setStartedAt] = useState<number | null>(null);
  /// A first Esc landed: the next one, or a click on the pill, discards.
  const [discardArmed, setDiscardArmed] = useState(false);
  /// What a run that could not answer left on disk, and the whole of what Retry
  /// needs. Held here rather than sent out through `onMessage`, which takes a
  /// sentence and has nowhere to put a path.
  const [savedAudio, setSavedAudio] = useState<string | null>(null);
  /// Each target's latest recording that gave words, and those words, until
  /// its draft is sent or emptied: Transcribe again reads it, a newer one into
  /// the same draft replaces it.
  const [kept, setKept] = useState<ReadonlyMap<T, { path: string; words: string }>>(new Map());
  const keptRef = useRef(kept);

  // The callbacks close over the composer's draft, which changes on every
  // keystroke; a ref keeps the returned functions stable so the button does not
  // re-register its handler as the reader types.
  const handlers = useRef({ onText, onReplace, onNeedsModel, onMessage, readDraft });
  handlers.current = { onText, onReplace, onNeedsModel, onMessage, readDraft };

  // Written through the ref and outside any updater, since React may run an
  // updater twice and a delete in one would go out twice.
  const setKeptNow = useCallback((next: ReadonlyMap<T, { path: string; words: string }>) => {
    keptRef.current = next;
    setKept(next);
  }, []);
  const keep = useCallback(
    (at: T, path: string, words: string) => {
      const before = keptRef.current.get(at);
      if (before && before.path !== path) void invoke("discard_recording", { path: before.path }).catch(() => {});
      setKeptNow(new Map(keptRef.current).set(at, { path, words }));
    },
    [setKeptNow],
  );
  const forget = useCallback(
    (at: T) => {
      const next = new Map(keptRef.current);
      next.delete(at);
      setKeptNow(next);
    },
    [setKeptNow],
  );
  // A draft sent, discarded or cleared has used its words: the recording goes.
  useEffect(
    () =>
      onDraftWrite(() => {
        for (const [at, last] of keptRef.current) {
          if (handlers.current.readDraft(at).trim()) continue;
          void invoke("discard_recording", { path: last.path }).catch(() => {});
          forget(at);
        }
      }),
    [onDraftWrite, forget],
  );

  // The live value, so `start` can take a copy without depending on it.
  const liveTarget = useRef(target);
  liveTarget.current = target;
  // The copy taken when recording began, which is what `onText` is given.
  const pinnedTarget = useRef(target);

  // Claimed synchronously, because `state` only moves once the IPC it is waiting
  // on resolves — so two ⌘D presses inside that gap both read `idle` and both
  // start. The backend replaces the first recording with the second, and whose
  // response lands last decides which target the surviving stream is filed
  // under. Cancel has the same shape from the other side: it sets `idle` before
  // its own call resolves, so a start pressed in that window can be killed by
  // the cancel it preceded.
  const inFlight = useRef(false);

  // Polled rather than pushed: a level is only interesting *now*, so a missed
  // reading should be a dropped frame and not a queued event arriving late.
  useEffect(() => {
    if (state !== "recording") {
      setLevel(0);
      return;
    }

    let live = true;
    const timer = setInterval(async () => {
      try {
        const next = await invoke<number>("transcription_level");
        if (live) setLevel(next);
      } catch {
        // A level that cannot be read is not worth interrupting a recording for.
      }
    }, LEVEL_MS);

    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [state]);

  const start = useCallback(async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    handlers.current.onMessage(null);
    // Read *before* the await, not after. `liveTarget` moves with the reader,
    // and the IPC below is a real gap — switching sessions inside it pinned the
    // session arrived at rather than the one spoken from, which is the exact bug
    // pinning exists to stop, just through a smaller window.
    const spokenFrom = liveTarget.current;

    try {
      const refusal = await invoke<{ kind: string } | null>("start_transcription");

      if (refusal?.kind === "needsModel") {
        handlers.current.onNeedsModel();
        return;
      }

      if (refusal?.kind === "needsPermission") {
        handlers.current.onMessage(
          "Dray needs microphone access. Turn it on in System Settings › Privacy & Security › Microphone.",
        );
        return;
      }

      // Committed only once the mic is actually open, so a refusal leaves the
      // previous recording's target alone.
      pinnedTarget.current = spokenFrom;
      // And leaves the kept recording on offer, for the same reason. Talking
      // again is the reader answering that offer — but a press that never
      // opened the microphone is not talking again, and clearing it above the
      // refusals took Retry off screen with the file still on disk, in the one
      // case (`needsModel`) where the retry is the whole point.
      setSavedAudio(null);
      setStartedAt(Date.now());
      setState("recording");
      // After the refusals, never before: a tone that plays and is then
      // followed by "Dray needs microphone access" has already told the reader
      // the mic is open.
      playDictationSound("start");
    } catch (e) {
      console.error("could not start recording", e);
      handlers.current.onMessage(String(e));
    } finally {
      inFlight.current = false;
    }
  }, []);

  /// The one place an outcome is read, so a retry cannot answer differently
  /// from the stop that preceded it.
  const apply = useCallback((outcome: TranscribeOutcome) => {
    switch (outcome.kind) {
      case "text":
        // The pair closes here rather than where the microphone did, since the
        // wait between the two is what the reader is listening for the end of.
        // Only on words: the outcomes below say their own piece, and this tone
        // would be claiming something landed.
        playDictationSound("stop");
        setSavedAudio(null);
        handlers.current.onText(outcome.value, pinnedTarget.current);
        break;
      case "textKept":
        playDictationSound("stop");
        setSavedAudio(null);
        // Written before it is kept, so the write's own check sees no entry.
        handlers.current.onText(outcome.value.text, pinnedTarget.current);
        keep(pinnedTarget.current, outcome.value.audioPath, outcome.value.text.trim());
        break;
      case "needsModel":
        // The audio is kept, so downloading a model and pressing Retry gets the
        // words already spoken rather than asking for them a second time.
        setSavedAudio(outcome.value.audioPath);
        handlers.current.onNeedsModel();
        break;
      case "noAudio":
        // The one failure with a cure the reader can act on, and the one that
        // used to be invisible.
        handlers.current.onMessage(
          IS_MAC
            ? "No sound was recorded. Check microphone access in System Settings › Privacy & Security › Microphone."
            // Windows hands a denied desktop app a silent stream, as a Mac does.
            : IS_WINDOWS
              ? "No sound was recorded. Check that desktop apps may use the microphone in Settings › Privacy & security › Microphone."
              // Linux gates no app's microphone, so silence there is a muted
              // or missing input, which the sound settings show.
              : "No sound was recorded. Check the microphone is connected and not muted in your sound settings.",
        );
        break;
      case "empty":
        setSavedAudio(null);
        handlers.current.onMessage("Nothing was said.");
        break;
      case "failed":
        setSavedAudio(outcome.value.audioPath);
        handlers.current.onMessage(
          outcome.value.audioPath
            ? `Transcription failed: ${outcome.value.message}`
            : `Transcription failed, and the recording could not be saved: ${outcome.value.message}`,
        );
        break;
    }
  }, [keep]);

  const stop = useCallback(async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    setState("transcribing");

    try {
      apply(await invoke<TranscribeOutcome>("stop_transcription"));
    } catch (e) {
      console.error("transcription failed", e);
      handlers.current.onMessage(String(e));
    } finally {
      setState("idle");
      inFlight.current = false;
    }
  }, [apply]);

  // The Mac going to sleep closed the microphone under a recording, and the
  // backend holds what it parked for the stop that comes next. Only a window
  // still drawing a recording asks: a stop already under way gets it anyway.
  const recording = useRef(false);
  recording.current = state === "recording";
  const stopRef = useRef(stop);
  stopRef.current = stop;
  useEffect(() => {
    const unlisten = listen("transcription_interrupted", () => {
      if (recording.current) void stopRef.current();
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  // Disarmed by any way out of recording, and by three seconds untouched.
  useEffect(() => {
    if (state !== "recording") setDiscardArmed(false);
  }, [state]);
  useEffect(() => {
    if (!discardArmed) return;
    const timer = setTimeout(() => setDiscardArmed(false), DISARM_MS);
    return () => clearTimeout(timer);
  }, [discardArmed]);

  /// Runs the kept recording through the model again.
  ///
  /// Same states as a stop, since from the reader's side it is the same wait —
  /// the spinner belongs in the same place whether the audio came from the
  /// microphone a moment ago or from disk.
  const retry = useCallback(async () => {
    if (inFlight.current || !savedAudio) return;
    inFlight.current = true;
    setState("transcribing");
    handlers.current.onMessage(null);

    try {
      apply(await invoke<TranscribeOutcome>("retry_transcription", { path: savedAudio }));
    } catch (e) {
      console.error("retrying the transcription failed", e);
      // The file is gone or unreadable, so the offer cannot stand: leaving
      // Retry on screen after this points at nothing.
      setSavedAudio(null);
      handlers.current.onMessage(String(e));
    } finally {
      setState("idle");
      inFlight.current = false;
    }
  }, [apply, savedAudio]);

  /// Reads a target's kept recording again, its new words in place of the
  /// ones it gave. A run that cannot answer says so and leaves those words.
  const again = useCallback(
    async (at: T) => {
      const last = keptRef.current.get(at);
      if (inFlight.current || !last) return;
      inFlight.current = true;
      setState("transcribing");
      handlers.current.onMessage(null);

      try {
        const outcome = await invoke<TranscribeOutcome>("retry_transcription", { path: last.path });
        switch (outcome.kind) {
          case "textKept":
          case "text": {
            const words = (outcome.kind === "text" ? outcome.value : outcome.value.text).trim();
            playDictationSound("stop");
            handlers.current.onReplace(last.words, words, at);
            if (outcome.kind === "textKept") keep(at, outcome.value.audioPath, words);
            else forget(at);
            break;
          }
          case "empty":
            // An empty answer deletes the file, so there is nothing left to read again.
            forget(at);
            handlers.current.onMessage("No words heard this time. The words from before stay.");
            break;
          case "needsModel":
            handlers.current.onNeedsModel();
            break;
          case "noAudio":
            break;
          case "failed":
            handlers.current.onMessage(`Transcription failed: ${outcome.value.message}`);
            break;
        }
      } catch (e) {
        console.error("transcribing again failed", e);
        forget(at);
        handlers.current.onMessage(String(e));
      } finally {
        setState("idle");
        inFlight.current = false;
      }
    },
    [keep, forget],
  );

  /// Throws the recording away. The words are the point of the press, so
  /// cancelling has to be a separate control from stopping — not a second
  /// meaning for the same one.
  const cancel = useCallback(async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    setState("idle");
    handlers.current.onMessage(null);

    try {
      await invoke("cancel_transcription").catch(() => {});
    } finally {
      inFlight.current = false;
    }
  }, []);

  /// Esc while recording, answering whether it was one. The first arms the
  /// discard rather than doing it, since one stray press would otherwise throw
  /// away everything said; the second discards.
  const armedRef = useRef(false);
  armedRef.current = discardArmed;
  const escape = useCallback(() => {
    if (!recording.current) return false;
    if (armedRef.current) void cancel();
    else setDiscardArmed(true);
    return true;
  }, [cancel]);

  /// What the button and the shortcut both do: start, or finish.
  const toggle = useCallback(() => {
    if (state === "idle") return start();
    if (state === "recording") return stop();

    // Mid-transcription there is nothing to toggle; the model is already running.
    return Promise.resolve();
  }, [state, start, stop]);

  return {
    state,
    level,
    startedAt,
    discardArmed,
    toggle,
    start,
    stop,
    cancel,
    escape,
    retry,
    savedAudio,
    again,
    kept,
  };
}
