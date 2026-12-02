import { useSyncExternalStore } from "react";

import { itemKey, type BotItem } from "@/lib/botTranscript";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { stripSenderPrefix } from "@/lib/relay";

/// The "React 👍 to approve" tip under a bot's reply to a task's report: which
/// replies it was shown under, and whether it is gone for good.
export type ApproveTip = { shown: string[]; done: boolean };

/// How many replies the tip is ever shown under.
export const TIP_LIMIT = 3;

/// The reactions that approve, as the bot prompt says.
export const APPROVALS = new Set(["👍", "✅"]);

const KEY = "dray.approveTip";
const NUDGE = "Stall nudge:";

/// The reply the tip goes under: the bot's last reply to the newest report a
/// task sent that it answered, while the reader has said nothing since. `null` once the
/// reader has spoken since, or on a reply they already reacted to. A stall
/// nudge and a routine's report are no task's finished work.
export function tipTarget(items: readonly BotItem[], reacted: ReadonlyMap<string, string>): string | null {
  let reply: BotItem | null = null;
  for (let i = items.length - 1; i >= 0; i--) {
    const item = items[i];
    if (item.kind === "user" || item.kind === "botMessage") return null;
    if (item.kind === "assistant") {
      reply ??= item;
      continue;
    }
    if (item.kind !== "report") continue;
    const p = item.event.payload;
    if (p.type !== "user_message" || p.from?.routine || stripSenderPrefix(p.text, p.from).startsWith(NUDGE)) {
      reply = null;
      continue;
    }
    // A report the bot let pass in silence: the reply before it still stands.
    if (!reply) continue;
    const id = itemKey(reply);
    return reacted.has(id) ? null : id;
  }
  return null;
}

/// Whether the tip goes under `target` now: one it was shown under, or a new
/// one while there is room. A new one waits out a `busy` turn, since the bot
/// may still add to its reply and the tip would move, counting twice.
export function showsTip(tip: ApproveTip, target: string | null, busy: boolean): boolean {
  if (!target || tip.done) return false;
  if (tip.shown.includes(target)) return true;
  return !busy && tip.shown.length < TIP_LIMIT;
}

let tip: ApproveTip | null = null;
const listeners = new Set<() => void>();

function current(): ApproveTip {
  tip ??= readLocalStorage<ApproveTip>(KEY, { shown: [], done: false });
  return tip;
}

function save(next: ApproveTip) {
  tip = next;
  writeLocalStorage(KEY, next);
  for (const fn of listeners) fn();
}

/// Counts `target` as one of the replies the tip was shown under.
export function noteTipShown(target: string) {
  const t = current();
  if (t.done || t.shown.includes(target) || t.shown.length >= TIP_LIMIT) return;
  save({ ...t, shown: [...t.shown, target] });
}

/// Takes the tip away for good: the reader approved once, or dismissed it.
export function retireTip() {
  if (!current().done) save({ ...current(), done: true });
}

/// The tip's state on this device, the same in every chat on screen.
export function useApproveTip(): ApproveTip {
  return useSyncExternalStore(
    (fn) => {
      listeners.add(fn);
      return () => void listeners.delete(fn);
    },
    current,
  );
}
