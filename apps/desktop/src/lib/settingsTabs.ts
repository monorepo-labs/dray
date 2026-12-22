import { HAS_DICTATION, HAS_ISLAND, IN_APP } from "@/lib/platform";

/// Every Settings tab, in sidebar order. Its own module so `App`, which loads
/// the Settings page lazily, can name a tab without pulling the page in.
export const ALL_SETTINGS_TABS = [
  "servers",
  "sandboxes",
  "projects",
  "import",
  "accounts",
  "cloud",
  "secrets",
  "transcription",
  "appearance",
  "spaces",
  "integrations",
  "browser",
  "shortcuts",
  "island",
  "labs",
  "composer",
  "breaks",
  "changelog",
  "about",
] as const;

export type SettingsTab = (typeof ALL_SETTINGS_TABS)[number];

/// Dray Island runs on a Mac, Linux and Windows, so elsewhere its tab would be
/// a page of controls for nothing. Labs is the island's experiments, so only
/// the app itself has it, never the browser client, which reaches no island.
export const SETTINGS_TABS: readonly SettingsTab[] = ALL_SETTINGS_TABS.filter(
  (t) => (HAS_ISLAND || t !== "island") && (HAS_DICTATION || t !== "transcription") && ((HAS_ISLAND && IN_APP) || t !== "labs"),
);

/// A tab this platform's Settings shows, read off a string from outside.
export function isSettingsTab(id: string): id is SettingsTab {
  return (SETTINGS_TABS as readonly string[]).includes(id);
}
