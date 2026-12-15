import { useSyncExternalStore } from "react";

/// How a face is painted: the glossy take after Yogesh's reference, lighter
/// top left, deeper at the foot, a soft glow inside the edge, which ships; or
/// the palette's flat fill, kept for a dev build's switch.
export type FaceFinish = "flat" | "gradient";

/// A dev build's own switch, kept in localStorage, beside the dev badge at
/// the sidebar's foot: there so Yogesh can judge a look in the running app
/// before anyone picks one. Not a setting; a release always reads the first value.
function devSwitch<T extends string>(key: string, values: readonly T[]) {
  // `globalThis`: a test imports this in Node, which has no localStorage.
  const saved = import.meta.env.DEV ? globalThis.localStorage?.getItem(key) : null;
  let value: T = values.find((v) => v === saved) ?? values[0];
  const listeners = new Set<() => void>();
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  };
  return {
    use: () => useSyncExternalStore(subscribe, () => value),
    set: (next: T) => {
      if (!import.meta.env.DEV) return;
      value = next;
      localStorage.setItem(key, next);
      for (const listener of listeners) listener();
    },
  };
}

const finish = devSwitch<FaceFinish>("dray.dev.faceFinish", ["gradient", "flat"]);

/// Which finish every face in the app draws: gradient, bar a dev build's switch.
export const useFaceFinish = finish.use;
export const setFaceFinish = finish.set;
