import type { Registered } from "./store.ts";
import type { To } from "./defaults.ts";

/// Handing something to a person's machine, over its own relay address. TLS
/// ends in the machine, so the relay between reads none of it.

/// A cold connection through the relay takes a second or two; past this the
/// machine is taken for asleep.
const TIMEOUT_MS = 8_000;

export type Message = {
  /// `team/channel`, opaque to the machine, which posts back with it.
  place: string;
  thread: string;
  /// Slack's id for it, by which the machine takes each message once.
  ts: string;
  user: string;
  who: string;
  words: string;
  to: To;
  earlier: { who: string; words: string }[];
  /// Whether some of the thread could not be read.
  partial: boolean;
};
export type Press = { place: string; thread: string; card: string; user: string; step: number; at: number };

/// Whether an address is one a machine may name. Only our own relay's: the
/// site calls it, and must not be pointed anywhere else.
export function usableAddress(address: string, anywhere = false): boolean {
  let url: URL;
  try {
    url = new URL(address);
  } catch {
    return false;
  }
  if (url.username || url.password || url.search || url.hash || url.pathname !== "/") return false;
  if (anywhere) return url.protocol === "https:" || url.hostname === "127.0.0.1";
  return url.protocol === "https:" && !url.port && /^[a-z0-9-]+\.relay\.drayhq\.com$/.test(url.hostname);
}

/// Whether the machine took it. Anything else is a machine that isn't
/// answering, whatever the reason.
export async function tell(machine: Registered, key: string, what: "hello" | "message" | "press", body: Message | Press | object) {
  try {
    const said = await fetch(new URL(`/${what}`, machine.address), {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${key}` },
      body: JSON.stringify(body),
      redirect: "error",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    return said.status === 200;
  } catch {
    return false;
  }
}
