import { lazy, Suspense, useEffect, useState } from "react";

import { useHolidayMode } from "@/hooks/useHoliday";

// The only way in: each part's code, and the pictures it names, are fetched on
// its first render. `App` renders none of these outside the holiday days.
// The living scene is drawn only where a Mirror frame asks, until it is picked.
const alive = () => import.meta.env.DEV && document.documentElement.dataset.holiday === "alive";
const Scene = lazy(() =>
  alive()
    ? import("@/components/holiday/HolidayAlive")
    : import("@/components/holiday/HolidayScene"),
);
const Logo = lazy(() => import("@/components/holiday/HolidayLogo"));
const Toggle = lazy(() => import("@/components/holiday/HolidayToggle"));

/// How long the scene stays after it is turned off, to fade and thaw.
const LEAVING = 1000;

/// Holiday mode as a part draws it: mounted while on or on its way out.
/// `byHand` once it was off on this page, so coming back is a change to show.
function usePart() {
  const on = useHolidayMode();
  const [here, setHere] = useState(on);
  const [byHand, setByHand] = useState(!on);
  if (on && !here) setHere(true);
  useEffect(() => {
    if (on) return;
    const id = setTimeout(() => {
      setHere(false);
      setByHand(true);
    }, LEAVING);
    return () => clearTimeout(id);
  }, [on]);
  return here ? { on, byHand } : null;
}

/// The Christmas scene behind the new task page, for its card's `backdrop`.
export function HolidayBackdrop() {
  const part = usePart();
  return part && <Suspense fallback={null}><Scene {...part} /></Suspense>;
}

/// The snow on the page's wordmark, inside its box.
export function HolidayWordmark() {
  const part = usePart();
  return part && <Suspense fallback={null}><Logo {...part} settles={alive()} /></Suspense>;
}

/// The snowflake at the foot of the page, on the composer's own column. It has
/// only the room the composer leaves: a draft that needs it all takes it, rather
/// than running under the button or scrolling the page sooner.
export function HolidayFoot() {
  return (
    <div className="pointer-events-none [container-type:size] mt-auto min-h-0 w-full shrink-[9999] basis-11">
      <div className="h-11 px-4 pt-1.5 [@container(max-height:43px)]:hidden">
        <div className="mx-auto max-w-3xl">
          <Suspense fallback={null}><Toggle /></Suspense>
        </div>
      </div>
    </div>
  );
}
