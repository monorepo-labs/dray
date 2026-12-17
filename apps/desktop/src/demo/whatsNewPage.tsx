import React, { useState } from "react";
import ReactDOM from "react-dom/client";

import WhatsNewPage from "@/components/WhatsNewPage";
import { TooltipProvider } from "@/components/ui/tooltip";
import { NEXT_RELEASE } from "@/demo/whatsNewData";
import { isSettingsTab } from "@/lib/settingsTabs";
import "../App.css";

/// The real What's New page on the next release's highlights (`NEXT_RELEASE`),
/// as the app raises it after an update. An action draws its link where the
/// app's `highlightAction` would, and does nothing; leaving the page shows Open
/// again. No theme bar: the page is the site's blue and white whatever the
/// site's blue and white whatever the theme.
function Demo() {
  const [open, setOpen] = useState(true);
  if (!open)
    return (
      <button type="button" className="m-10 cursor-pointer underline" onClick={() => setOpen(true)}>
        Open What's New
      </button>
    );
  return <WhatsNewPage highlights={NEXT_RELEASE} actionFor={actionFor} onClose={() => setOpen(false)} />;
}

/// A settings tab this build lacks draws no link in the app, so none here.
function actionFor(target: string): (() => void) | null {
  const tab = /^settings\/(.+)$/.exec(target)?.[1];
  return tab && !isSettingsTab(tab) ? null : () => {};
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>
      <Demo />
    </TooltipProvider>
  </React.StrictMode>,
);
