import type { ReactNode } from "react";

import { TooltipProvider } from "@/components/ui/tooltip";

// `mirror frame snap` hosts the frame in a data: page, where the frame's
// localStorage throws on access; Dray reads it while its modules load.
try {
  window.localStorage.getItem("mirror");
} catch {
  const mem = new Map<string, string>();
  const storage = {
    getItem: (k: string) => mem.get(k) ?? null,
    setItem: (k: string, v: string) => void mem.set(k, String(v)),
    removeItem: (k: string) => void mem.delete(k),
    clear: () => mem.clear(),
    key: (i: number) => [...mem.keys()][i] ?? null,
    get length() {
      return mem.size;
    },
  };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true });
  Object.defineProperty(window, "sessionStorage", { value: storage, configurable: true });
}

export default function Frame({ children }: { children: ReactNode }) {
  return <TooltipProvider>{children}</TooltipProvider>;
}
