import { useSyncExternalStore } from "react";

/// How a face is painted: the palette's flat fill, or the glossy take after
/// Yogesh's reference: lighter top left, deeper at the foot, a soft glow
/// inside the edge.
export type FaceFinish = "flat" | "gradient";

/// Which finish every face in the app draws: flat, bar a dev build's own
/// switch (the dev badge at the sidebar's foot), there so Yogesh can judge the
/// gradient in the running app before anyone picks one. Not a setting.
const KEY = "dray.dev.faceFinish";
// `globalThis`: a test imports this in Node, which has no localStorage.
let finish: FaceFinish = import.meta.env.DEV && globalThis.localStorage?.getItem(KEY) === "gradient" ? "gradient" : "flat";
const listeners = new Set<() => void>();

export function useFaceFinish(): FaceFinish {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => finish,
  );
}

/// Flips every face's finish. Dev builds only.
export function setFaceFinish(next: FaceFinish) {
  if (!import.meta.env.DEV) return;
  finish = next;
  localStorage.setItem(KEY, next);
  for (const listener of listeners) listener();
}
