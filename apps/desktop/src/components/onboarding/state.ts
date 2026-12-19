import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { gatesSignIn, ONBOARDED, SIGNED_IN } from "@/lib/signInGate";
import type { Harness, ModelId } from "@/types/events";

const changed = channel<void>();

/// Onboarding's welcome and setup (#1421) are shown once, on first launch,
/// ahead of the sign-in gate. Only where the gate stands, so it plays before sign-in; and never for
/// a reader this app has seen signed in, who used Dray before onboarding
/// existed.
let on =
  gatesSignIn(import.meta.env) && localStorage.getItem(ONBOARDED) !== "1" && localStorage.getItem(SIGNED_IN) !== "1";

/// Whether onboarding is on screen.
export function useOnboarding(): boolean {
  return useSyncExternalStore(changed.subscribe, () => on);
}

/// Set from setup's end until the bot's pages are done. They come after the
/// sign-in gate, so a quit at the gate, or a restart there, reopens on them.
const BOT_STEPS = "dray.onboardingBot";
let botOn = localStorage.getItem(BOT_STEPS) === "1";

/// Setup is done, here for good: the sign-in gate is next, or the app for a
/// reader already signed in, with the bot's pages over it.
export function finishSetup() {
  localStorage.setItem(ONBOARDED, "1");
  localStorage.setItem(BOT_STEPS, "1");
  on = false;
  botOn = true;
  changed.emit();
}

/// Whether the bot's pages are owed: drawn once the app is past the gate.
export function useBotOnboarding(): boolean {
  return useSyncExternalStore(changed.subscribe, () => botOn);
}

/// Whether either half of onboarding shows this run. Both start only from
/// launch state, so the app reads this once, on mount.
export function onboardingThisRun(): boolean {
  return on || botOn;
}

/// The bot's pages are done; Dray Bot's chat is next.
export function finishOnboarding() {
  localStorage.removeItem(BOT_STEPS);
  botOn = false;
  changed.emit();
}

/// What onboarding hands the app with the ask: the agent the bot runs on, and
/// the first task to send it, where one was picked.
export type DrayBotAsk = { prompt: string | null; agent: { harness: Harness; model: ModelId } | null };

let openBot = false;
let asked: DrayBotAsk = { prompt: null, agent: null };

/// Asks the app to open Dray Bot's chat once it can, on `ask.agent`, and send
/// `ask.prompt` there. The ask waits for the app to have a Dray Bot to open.
export function askToOpenDrayBot(ask: DrayBotAsk = { prompt: null, agent: null }) {
  openBot = true;
  asked = ask;
  changed.emit();
}

/// Whether Dray Bot's chat is waiting to be opened; `takeDrayBotAsk` clears it.
export function useDrayBotAsk(): boolean {
  return useSyncExternalStore(changed.subscribe, () => openBot);
}

/// Clears the ask, answering what came with it.
export function takeDrayBotAsk(): DrayBotAsk {
  const ask = asked;
  openBot = false;
  asked = { prompt: null, agent: null };
  changed.emit();
  return ask;
}
