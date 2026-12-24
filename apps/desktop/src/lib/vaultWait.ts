/// A server's refusal after too many wrong passphrases (#2488), said and read
/// the way its `vault/tries.rs` words it.

/// "Too many tries. Try again in 4 min.", in seconds for the last minute.
export function waitWords(seconds: number): string {
  const left = seconds < 60 ? `${seconds} sec` : `${Math.ceil(seconds / 60)} min`;
  return `Too many tries. Try again in ${left}.`;
}

/// The seconds a refusal says to wait, or null where `error` is another one.
export function waitIn(error: unknown): number | null {
  const said = /Too many tries\. Try again in (\d+) (sec|min)\./.exec(String(error));
  return said && Number(said[1]) * (said[2] === "min" ? 60 : 1);
}
