import type { ReactNode } from "react";

import { TooltipProvider } from "@/components/ui/tooltip";

// Mirror's wrapper for every frame: the look the app starts in, as
// index.html's pre-paint script and `useGlass` give it.
//
// Default palette, dark mode (`DEFAULT_MODE`), glass surfaces. Mirror's own
// light/dark switch only toggles `.dark` on <html>; Dray's palettes key on
// `data-mode`, so the attributes are set here. `.dark` goes on a wrapper
// rather than <html>, since Tailwind's `dark:` matches any ancestor and
// Mirror's switch would strip it from <html>. No `data-vibrancy`: there is no
// desktop behind a frame, which is the app's own fullscreen look.
const html = document.documentElement;
html.dataset.theme ||= "default";
html.dataset.mode = "dark";
html.dataset.transparency = "";
html.style.colorScheme = "dark";

export default function Frame({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <div className="dark contents">{children}</div>
    </TooltipProvider>
  );
}
