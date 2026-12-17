import type { ChangelogHighlight, Highlight } from "@/lib/changelog";

const card = (title: string, body: string, art: string, alt: string, action: ChangelogHighlight["action"] = null): Highlight => ({
  version: "next",
  item: {
    title,
    body,
    media: [{ kind: "image", url: `/demo/whats-new/${art}-white.png`, alt }],
    highlight: { apps: ["desktop"], action },
  },
});

const SANDBOXES = { label: "Open Sandboxes settings", target: "settings/sandboxes" };

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Any ACP agent, from the registry or a command (#2249).
  card(
    "Run any agent that speaks ACP",
    "Add one from the ACP registry or as your own command, like omp, and give it tasks like any other agent.",
    "acp-agents",
    "Amp, Gemini CLI and goose from the ACP registry, and omp added as a command, picked",
    { label: "Open Agents settings", target: "settings/accounts" },
  ),
  // Sandbox adapters, Cubicle first (#2248).
  card(
    "Plug in any sandbox provider",
    "An adapter brings a provider in beside Boat, and tasks run on it the same way. Cubicle is the first.",
    "sandbox-adapters",
    "Cubicle's adapter folder, and Cubicle picked beside Boat and E2B",
    SANDBOXES,
  ),
  // Browser profiles (#1990).
  card(
    "Sign in once, every task stays signed in",
    "Tasks share one browser profile by default. Make named ones with their own faces, and give each space its own.",
    "browser-profiles",
    "Three browser profiles, each with its own face: Default for every task, Work for a space, Personal",
    { label: "Open Browser settings", target: "settings/browser" },
  ),
  // Island Labs: replies read aloud, bubbles, hold to talk.
  card(
    "Talk with your bots from the island",
    "Turn on Island Labs to hear bot replies read aloud and see them as message bubbles. Hold to talk, release to send.",
    "island-labs",
    "The island with a bot's reply in a bubble, being read aloud, and Hold to talk under it",
    { label: "Open Island settings", target: "settings/island" },
  ),
  // Any machine, the project added on send (#2251).
  card(
    "Start a task on any of your machines",
    "Pick one that doesn't have the project yet, and Dray adds it there when you send.",
    "machine-pick",
    "devbox picked in the machine list though it has no copy of the project, and the line saying sending adds it",
  ),
];
