import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { readLocalStorage } from "@/hooks/useLocalStorage";
import { IS_LINUX, IS_MAC } from "@/lib/platform";
import { invoke } from "@/lib/transport";

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const changed = channel<void>();
reduced.addEventListener("change", () => changed.emit());

/// A dev build's say in whether it moves, for measuring one against the other:
/// `VITE_DRAY_HOLIDAY=moves` or `still`, or `dray.holidayMoves` in localStorage.
function forced(): boolean | null {
  const asked = import.meta.env.VITE_DRAY_HOLIDAY;
  if (asked === "moves" || asked === "still") return asked === "moves";
  return readLocalStorage<boolean | null>("dray.holidayMoves", null);
}
const moves = import.meta.env.DEV ? forced() : null;

/// Whether this machine draws with no GPU: every frame of anything then
/// repaints the window on the CPU, some 15% of a core for each frame a second.
/// Still until Linux has answered. A Mac always has one, so it is never asked.
let software = moves === null ? !IS_MAC : !moves;

async function ask(): Promise<boolean> {
  // WebKit names no renderer, so the machine is asked.
  if (IS_LINUX) return invoke<boolean>("draws_in_software");
  return !document.createElement("canvas").getContext("webgl", { failIfMajorPerformanceCaveat: true });
}
if (software && moves === null)
  void ask()
    .catch(() => false)
    .then((is) => {
      software = is;
      changed.emit();
    });

/// Whether the scene holds still: the reader asked for less motion, or the
/// machine would pay too much for it.
export function useStillness(): boolean {
  return useSyncExternalStore(changed.subscribe, () => software || reduced.matches);
}
