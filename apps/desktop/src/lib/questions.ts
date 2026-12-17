import { useSyncExternalStore } from "react";

import { invoke, listen, type ServerId } from "@/lib/transport";
import type { OpenQuestion, QuestionsChanged } from "@/types/events";

/// Every server's open questions (#1937), by session. A connect's `live_state`
/// carries the whole list, and `questions_changed` one session's as it moves,
/// so nothing here is ever merged: each answer replaces what it covers.
const byServer = new Map<ServerId, Map<string, OpenQuestion[]>>();
/// Which server holds each session's questions, for a dismiss to go back to.
const serverOf = new Map<string, ServerId>();
let snapshot: ReadonlyMap<string, readonly OpenQuestion[]> = new Map();
const listeners = new Set<() => void>();
const NONE: readonly OpenQuestion[] = [];

function publish() {
  const all = new Map<string, OpenQuestion[]>();
  for (const [server, sessions] of byServer) {
    for (const [id, questions] of sessions) {
      serverOf.set(id, server);
      if (questions.length) all.set(id, questions);
    }
  }
  snapshot = all;
  listeners.forEach((l) => l());
}

function replaceServer(server: ServerId, questions: readonly OpenQuestion[]) {
  const sessions = new Map<string, OpenQuestion[]>();
  for (const q of questions) sessions.set(q.sessionId, [...(sessions.get(q.sessionId) ?? []), q]);
  byServer.set(server, sessions);
  publish();
}

/// Keeps the store current. A server too old to keep questions sends none,
/// which reads as none open.
export function listenForQuestions(): () => void {
  const connects = listen<{ questions?: OpenQuestion[] }>("live_state", ({ server, payload }) =>
    replaceServer(server, payload.questions ?? []),
  );
  const changes = listen<QuestionsChanged>("questions_changed", ({ server, payload }) => {
    const sessions = byServer.get(server) ?? new Map<string, OpenQuestion[]>();
    sessions.set(payload.sessionId, payload.questions);
    byServer.set(server, sessions);
    publish();
  });
  return () => {
    void connects.then((off) => off());
    void changes.then((off) => off());
  };
}

/// Asks `server` for its list where nothing has said yet, for a webview that
/// was not listening when the server connected.
export async function askQuestions(server: ServerId): Promise<void> {
  if (byServer.has(server)) return;
  try {
    replaceServer(server, await invoke<OpenQuestion[]>("open_questions", {}, server));
  } catch {
    // An older server: it keeps none.
  }
}

/// Takes a question off every device's card, on the server that keeps it.
export async function dismissQuestion(q: OpenQuestion): Promise<void> {
  const server = serverOf.get(q.sessionId);
  const sessions = server ? byServer.get(server) : undefined;
  const held = sessions?.get(q.sessionId);
  if (sessions && held) {
    sessions.set(
      q.sessionId,
      held.filter((h) => h.id !== q.id),
    );
    publish();
  }
  await invoke("dismiss_question", { sessionId: q.sessionId, id: q.id }, server);
}

/// One session's open questions, newest first, leaving out any a harness's
/// question card still holds: the card answers those itself.
export function useQuestions(sessionId: string | null | undefined): readonly OpenQuestion[] {
  const all = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => snapshot,
  );
  const held = (sessionId && all.get(sessionId)) || NONE;
  return held;
}

/// Shown on the card, newest first. A harness's question card answers its own
/// questions while the session is behind one, so those wait until it is gone.
export function cardQuestions(questions: readonly OpenQuestion[], asking: boolean): OpenQuestion[] {
  return questions.filter((q) => !(q.requestId && asking)).sort((a, b) => b.askedAt.localeCompare(a.askedAt));
}
