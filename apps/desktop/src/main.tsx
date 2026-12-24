import React from "react";
import ReactDOM from "react-dom/client";
import "streamdown/styles.css";
import App from "./App";
import AccountGate from "@/components/AccountGate";
import CrashScreen from "@/components/CrashScreen";
import Onboarding, { BotOnboarding } from "@/components/onboarding/Onboarding";
import { trackActiveDay } from "@/lib/analytics";
import { copyChipText } from "@/lib/chipCopy";
import { onFocusChange } from "@/lib/focus";
import { startScriptErrorReports } from "@/lib/scriptErrors";
import { cancelsWindow, runUnhandledEscape } from "@/lib/escape";
import { applyIsland } from "@/lib/island";
import { markKeyFocus } from "@/lib/keyFocus";
import { guardSecretKeys } from "@/lib/secretKeys";
import { gatesSignIn } from "@/lib/signInGate";
import { noteUseDay } from "@/lib/signInNudge";
import { startSurveys } from "@/lib/surveys";
import { startAgentUpdateChecks } from "@/hooks/useAgentUpdates";
import { applyZoom } from "@/lib/zoom";

// First, so a throw anywhere below is heard. Module scope for the reason
// given next: it lives for the process.
startScriptErrorReports();

// Coming back to check on a session an agent is running sends no prompt and
// starts nothing, so it is the one kind of use the backend's own call sites
// cannot see. Subscribed here rather than from an effect: it lives for the
// process, and StrictMode double-invokes a mount.
onFocusChange((focused) => {
  if (!focused) return;
  trackActiveDay();
  noteUseDay();
});
// Launch counts too, as it does for `active_day`: a window that opens
// frontmost reports no focus change.
noteUseDay();

// Here for the same reason, and not in an effect for the same reason: the SDK
// lives for the process, and a mount that runs twice would initialise it twice.
// It refuses itself under DRAY_NO_ANALYTICS, so this is unconditional.
void startSurveys();
startAgentUpdateChecks();
void applyIsland();
markKeyFocus();
guardSecretKeys();
// A path drawn as an `@name` chip copies as the path, wherever it is selected.
document.addEventListener("copy", copyChipText);
// The webview opens at 100% whatever the reader left it at.
applyZoom();
// An Escape or ⌘. nothing handled is passed on to the window, which macOS reads
// as "leave fullscreen". On `window` in bubble phase, so every handler on the
// document has already had the key and still sees `defaultPrevented` unset.
// The app's own last answer to Escape runs here for the same reason.
window.addEventListener("keydown", (e) => {
  if (!cancelsWindow(e)) return;
  runUnhandledEscape(e);
  e.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <CrashScreen>
      {gatesSignIn(import.meta.env) ? (
        <AccountGate>
          <App />
          {/* Past the gate, so it knows who signed in. */}
          <BotOnboarding />
        </AccountGate>
      ) : (
        <>
          <App />
          <BotOnboarding />
        </>
      )}
      {/* Over the gate as well as the app: a new reader meets it first. */}
      <Onboarding />
    </CrashScreen>
  </React.StrictMode>,
);
