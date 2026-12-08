import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { onServerConnected, remoteServers } from "@/lib/servers";
import { invoke, listen, LOCAL, serverOfSession, type ServerId } from "@/lib/transport";
import type { PromptSuggestionEvent, SessionStatusEvent } from "@/types/events";

/// Claude Code's guess at the reader's next prompt, by session (#1894), and
/// Settings' switch for it. A module store: the composer reads one session's,
/// Settings the switch, and both move on server events alone.
///
/// The server holds the same map (`live_state`'s `suggestions`) under the same
/// rule — a session going `in_progress` retires its guess — so a client that
/// reconnects, or a phone, reads what one connected throughout would.

const suggestions = new Map<string, string>();
/// `null` until This Mac's server answers.
let enabled: boolean | null = null;
let started = false;
const changed = channel<void>();

function start() {
  if (started) return;
  started = true;
  void listen<PromptSuggestionEvent>("prompt_suggestion", ({ payload }) => {
    suggestions.set(payload.sessionId, payload.text);
    changed.emit();
  });
  void listen<SessionStatusEvent>("session_status", ({ payload }) => {
    if (payload.status !== "in_progress" || !suggestions.delete(payload.sessionId)) return;
    changed.emit();
  });
  void listen<{ suggestions?: PromptSuggestionEvent[] }>("live_state", ({ payload, server }) => {
    // An older server sends no list, and knows of no suggestions either.
    for (const id of [...suggestions.keys()]) if (serverOfSession(id) === server) suggestions.delete(id);
    for (const s of payload.suggestions ?? []) suggestions.set(s.sessionId, s.text);
    changed.emit();
  });
  void listen<boolean>("prompt_suggestions_changed", ({ payload, server }) => {
    if (server === LOCAL) setEnabled(payload);
  });
  // A remote server keeps its own copy of the switch, since it spawns the
  // children there; it is told This Mac's once that is read, and again on
  // every connect after.
  void invoke<boolean>("prompt_suggestions", {}, LOCAL)
    .then((on) => {
      setEnabled(on);
      tellRemotes(on);
    })
    .catch(() => {});
  onServerConnected((server) => {
    if (server !== LOCAL && enabled !== null) tell(server, enabled);
  });
}

/// Off drops what is held, as the server's `Live` does, so switching back on
/// draws nothing stale.
function setEnabled(on: boolean) {
  enabled = on;
  if (!on) suggestions.clear();
  changed.emit();
}

function tellRemotes(on: boolean) {
  for (const s of remoteServers()) if (s.status === "connected") tell(s.id, on);
}

function tell(server: ServerId, on: boolean) {
  // An older server answers `unknown command`, and makes no suggestions.
  void invoke("set_prompt_suggestions", { on }, server).catch(() => {});
}

function subscribe(listener: () => void): () => void {
  start();
  return changed.subscribe(listener);
}

/// `sessionId`'s suggested next prompt, or `null` with none or the switch off.
export function usePromptSuggestion(sessionId: string | null | undefined): string | null {
  return useSyncExternalStore(subscribe, () =>
    enabled === false || !sessionId ? null : (suggestions.get(sessionId) ?? null),
  );
}

/// Settings' switch: `null` until read.
export function usePromptSuggestionsEnabled(): boolean | null {
  return useSyncExternalStore(subscribe, () => enabled);
}

/// Sets the switch on This Mac's server, then on every remote one connected,
/// each of which spawns its own children.
export async function setPromptSuggestions(on: boolean): Promise<void> {
  setEnabled(await invoke<boolean>("set_prompt_suggestions", { on }, LOCAL));
  tellRemotes(on);
}
