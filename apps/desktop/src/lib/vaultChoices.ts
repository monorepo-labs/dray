import type { SecretTask } from "@/types/events";

/// Which vault a card's Save to Vault keeps the value in: the card's own
/// machine, or for a bot's card the task's machine it relays.
export type VaultPlace = "card" | "task";

export type VaultChoice = { place: VaultPlace; label: string };

/// The machines Save to Vault offers on a card, its default first. A task's
/// own card keeps to its machine. A bot's card for a task on another machine
/// offers the bot's and the task's and nothing else, so the machine the app
/// runs on is never added beside them; a task's server from before keeps
/// nothing, and leaves the bot's alone.
export function vaultChoices(cardLabel: string, task?: SecretTask): VaultChoice[] {
  const card: VaultChoice = { place: "card", label: cardLabel };
  return task?.keeps ? [card, { place: "task", label: task.machine }] : [card];
}
