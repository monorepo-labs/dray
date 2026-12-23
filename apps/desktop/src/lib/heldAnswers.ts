import { channel } from "@/lib/channel";
import { wakeIfAsleep } from "@/lib/boat";
import { onServerConnected, serverConnected } from "@/lib/servers";
import { invoke, serverOfSession, type ServerId } from "@/lib/transport";
import type { AgentEvent, AgentEventPayload, Harness } from "@/types/events";

/// A card's answer whose session's server could not be reached: sent once
/// that server's socket is back, then dropped whatever it answers, since a
/// task gone or a child that died with its machine has nobody left to tell.
type Held = { server: ServerId; cmd: string; args: Record<string, unknown>; requestIds: string[] };

/// What a card answered here closes, so it leaves the chat at once.
export type HeldCard =
  | { kind: "permission"; sessionId: string; harness?: Harness; requestId: string }
  | { kind: "secret"; sessionId: string; harness?: Harness; requests: { requestId: string; name: string }[] };

let held: Held[] = [];
const closed = channel<AgentEvent>();
let watching = false;

/// Hears the closing events of cards answered while their server was down, as
/// if that server had sent them. Never logged: the server's own answer lands
/// once it is back.
export const onHeldClose = closed.subscribe;

/// Whether `requestId`'s answer is waiting for its server: its card is closed
/// here, so a reconnect's `live_state` must not draw it again before it lands.
export const answerHeld = (requestId: string): boolean => held.some((h) => h.requestIds.includes(requestId));

/// The server failed to carry the call, as opposed to refusing it.
export function unreached(error: unknown): boolean {
  return /is not connected|lost the connection to|connection closed before the server answered/.test(String(error));
}

/// Answers a card on its session's server. Where that server can't be
/// reached, the card closes here and the answer goes once it is back.
export async function answerCard(cmd: string, args: Record<string, unknown>, card: HeldCard): Promise<void> {
  const server = serverOfSession(card.sessionId);
  if (serverConnected(server)) {
    try {
      await invoke(cmd, args, server);
      return;
    } catch (e) {
      if (!unreached(e)) throw e;
    }
  }
  hold(server, cmd, args, card);
}

/// Answers a secret card. A decline is held like any card's answer; a value
/// first wakes a stopped sandbox, since it can't wait in this app.
export async function answerSecretCard(
  cmd: string,
  args: Record<string, unknown>,
  card: Extract<HeldCard, { kind: "secret" }>,
  declined: boolean,
): Promise<void> {
  if (declined) return answerCard(cmd, args, card);
  const server = serverOfSession(card.sessionId);
  await wakeIfAsleep(server);
  await invoke(cmd, args, server);
}

function hold(server: ServerId, cmd: string, args: Record<string, unknown>, card: HeldCard) {
  watch();
  const requestIds = card.kind === "permission" ? [card.requestId] : card.requests.map((r) => r.requestId);
  held = [...held, { server, cmd, args, requestIds }];
  for (const payload of closingPayloads(card)) {
    closed.emit({
      id: `held-${crypto.randomUUID()}`,
      sessionId: card.sessionId,
      harness: card.harness ?? "claude_code",
      seq: -1,
      ts: new Date().toISOString(),
      turnId: null,
      subagent: null,
      payload,
    });
  }
}

/// What closes `card` without drawing a row: a decision marked automatic, or a
/// secret withdrawn. The server's own answer draws the row once it lands.
export function closingPayloads(card: HeldCard): AgentEventPayload[] {
  if (card.kind === "permission") {
    return [
      { type: "permission_decided", requestId: card.requestId, toolUseId: "", behavior: "deny", label: "", automatic: true },
    ];
  }
  return card.requests.map(({ requestId, name }) => ({ type: "secret_answered", requestId, name, outcome: "withdrawn" }));
}

function watch() {
  if (watching) return;
  watching = true;
  onServerConnected((server) => void flush(server));
}

/// Sends every answer held for `server`, oldest first.
export async function flush(server: ServerId): Promise<void> {
  const mine = held.filter((h) => h.server === server);
  for (const h of mine) {
    try {
      await invoke(h.cmd, h.args, server);
    } catch (e) {
      if (unreached(e)) return;
      console.warn("held answer refused", h.cmd, e);
    }
    held = held.filter((x) => x !== h);
  }
}

/// For tests.
export function resetHeld() {
  held = [];
}
