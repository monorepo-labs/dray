/// A server's wait after too many wrong vault passphrases (#2488), counted
/// down here on both of this machine's clocks. The further along of the two
/// wins, so a clock set back never holds the button off past the wait.
export type Wait = { ms: number; wall: number; steady: number };

export const startWait = (ms: number): Wait => ({ ms, wall: Date.now(), steady: performance.now() });

/// Milliseconds left of `wait`.
export function waitLeft(wait: Wait, wall = Date.now(), steady = performance.now()): number {
  return Math.max(0, wait.ms - Math.max(wall - wait.wall, steady - wait.steady));
}

/// The server's own words for it (`too_many` in vault_tries.rs), so the line
/// it sent and the one counting down read the same.
export function tooManyTries(ms: number): string {
  const secs = Math.max(1, Math.ceil(ms / 1000));
  return `Too many tries. Try again in ${secs < 60 ? `${secs} sec` : `${Math.ceil(secs / 60)} min`}.`;
}

/// The wait a refusal names, in milliseconds: all there is to go on where the
/// vault is a bot's task machine's, whose status never reaches this app.
export function waitSaid(message: string): number | null {
  const [, n, unit] = /Too many tries\. Try again in (\d+) (sec|min)\./.exec(message) ?? [];
  return n ? Number(n) * (unit === "min" ? 60_000 : 1000) : null;
}
