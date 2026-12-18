import { useMemo, useSyncExternalStore } from "react";

import { useAgentAvailability } from "@/hooks/useAgentAvailability";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { type BuiltinHarness, isAcpHarness } from "@/lib/acpAgents";
import { channel } from "@/lib/channel";
import { HARNESS_ORDER } from "@/lib/model";
import { LOCAL, type ServerId } from "@/lib/transport";
import type { Harness } from "@/types/events";

/// Stores the agents turned *off*, so an agent a later build adds starts on.
const KEY = "ade.disabledAgents";

/// A module store rather than `useLocalStorage`: Settings writes it while the
/// composer's picker and `App`'s chord read it, and per-hook copies would only
/// agree after a reload.
const changed = channel<void>();

let off: Harness[] = readLocalStorage<Harness[]>(KEY, []);
let enabled: BuiltinHarness[] = read();

function read(): BuiltinHarness[] {
  const on = HARNESS_ORDER.filter((h) => !off.includes(h));
  // Every agent off leaves the composer nothing to start a session in.
  return on.length ? on : HARNESS_ORDER;
}

/// Turns one agent on or off in the composer's picker. Refuses to turn off the
/// last built-in standing: an added agent can go missing with its server.
export function setAgentEnabled(harness: Harness, on: boolean) {
  const nextOff = on ? off.filter((h) => h !== harness) : off.includes(harness) ? off : [...off, harness];
  if (!isAcpHarness(harness) && !HARNESS_ORDER.some((h) => !nextOff.includes(h))) return;
  off = nextOff;
  enabled = read();
  writeLocalStorage(KEY, off);
  changed.emit();
}

/// The built-in agents the picker offers, in picker order. Sessions already
/// running on a disabled agent are untouched.
export function useEnabledAgents(): BuiltinHarness[] {
  return useSyncExternalStore(changed.subscribe, () => enabled, () => enabled);
}

/// The agents switched off, added ones included.
export function useOff(): Harness[] {
  return useSyncExternalStore(changed.subscribe, () => off, () => off);
}

/// Whether an agent is on in the picker.
export function useAgentEnabled(harness: Harness): boolean {
  return !useOff().includes(harness);
}

/// Every agent the picker offers on `server` and ⌘⇧A steps through: the
/// built-ins left on, then the agents added there that can run.
export function usePickerAgents(server: ServerId = LOCAL): Harness[] {
  const builtins = useEnabledAgents();
  const offNow = useOff();
  const availability = useAgentAvailability(server);
  return useMemo(() => {
    const added = (availability ?? [])
      .filter((a) => a.acp && a.available && !offNow.includes(a.harness))
      .map((a) => a.harness);
    return added.length ? [...builtins, ...added] : builtins;
  }, [builtins, offNow, availability]);
}
