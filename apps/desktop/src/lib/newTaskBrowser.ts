import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";

/// The New task page's browser (#1987). Its id is the one the next task sent
/// from that page takes, so the tabs opened here are the task's once it
/// starts, already on the profile it starts on: its own under the per-task
/// setting, its space's, or a pick made from the toolbar.
let id: string = crypto.randomUUID();
/// Whether the page's browser fills the view, in place of the composer.
let lit = false;
let snapshot = { id, lit };

const { emit, subscribe } = channel<void>();

function changed() {
  snapshot = { id, lit };
  emit();
}

export function useNewTaskBrowser(): { id: string; lit: boolean } {
  return useSyncExternalStore(subscribe, () => snapshot);
}

export const newTaskBrowserId = () => id;

export function lightNewTaskBrowser(on: boolean) {
  if (lit === on) return;
  lit = on;
  changed();
}

/// Hands the id to the task being sent and readies a fresh one, so the page
/// opens empty again behind it.
export function takeNewTaskId(): string {
  const taken = id;
  id = crypto.randomUUID();
  lit = false;
  changed();
  return taken;
}

/// Puts a taken id back after a send that made no task, so the tabs and
/// profile pick readied under it come back to the page for the retry.
export function giveBackNewTaskId(taken: string) {
  if (id === taken) return;
  id = taken;
  changed();
}
