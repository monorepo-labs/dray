import { readLocalStorage } from "@/hooks/useLocalStorage";

/// A trial (#1787): the reader's bubbles in a bot chat take that bot's colour.
/// Dev builds alone carry the switch, so it can be judged on and off in the
/// whole app before deciding whether it ships; a release never sets the
/// attribute and draws the bubble as before.
export const BOT_TINT_TRIAL = import.meta.env.DEV;

export const BOT_TINT_KEY = "dray.botTint";

/// Puts the pick on `<html>`, where App.css reads it.
export function applyBotTint(on: boolean = readLocalStorage(BOT_TINT_KEY, true)): void {
  if (!BOT_TINT_TRIAL) return;
  document.documentElement.toggleAttribute("data-bot-tint", on);
}
