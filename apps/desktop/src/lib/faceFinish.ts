import { useSyncExternalStore } from "react";

/// How a face is painted: the palette's flat fill, or the glossy take after
/// Yogesh's reference: lighter top left, deeper at the foot, a soft glow
/// inside the edge.
export type FaceFinish = "flat" | "gradient";

/// The gradient's eyes in the dark theme: light as built, or dark to compare.
export type GlossEyes = "light" | "dark";

/// How strong the gradient's highlight and edge glow are: `between` as built,
/// then `middle` and `before` (the first take) stronger, `now` softer.
export type GlossGlow = "between" | "middle" | "before" | "now";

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
    /// The next value round, for a switch that steps through them.
    next: () => values[(values.indexOf(value) + 1) % values.length],
    set: (next: T) => {
      if (!import.meta.env.DEV) return;
      value = next;
      localStorage.setItem(key, next);
      for (const listener of listeners) listener();
    },
  };
}

const finish = devSwitch<FaceFinish>("dray.dev.faceFinish", ["flat", "gradient"]);
const glossEyes = devSwitch<GlossEyes>("dray.dev.glossEyes", ["light", "dark"]);
const glossGlow = devSwitch<GlossGlow>("dray.dev.glossGlow", ["between", "middle", "before", "now"]);

/// Which finish every face in the app draws: flat, bar a dev build's switch.
export const useFaceFinish = finish.use;
export const setFaceFinish = finish.set;

/// Whether gradient faces keep light eyes in the dark theme: yes, bar a dev
/// build's switch.
export const useGlossEyes = glossEyes.use;
export const setGlossEyes = glossEyes.set;

/// The gradient's glow strength: as built, bar a dev build's switch.
export const useGlossGlow = glossGlow.use;
export const stepGlossGlow = () => glossGlow.set(glossGlow.next());
