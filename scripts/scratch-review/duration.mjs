// Scratch file for testing the Claude Code Review re-review; never merged.

/** Formats a millisecond count as "1h 2m 3s", dropping leading zero units. */
export function formatDuration(ms) {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

/** Parses formatDuration's output back into milliseconds: "1h 2m 3s" → 3723000. */
export function parseDuration(text) {
  const unit = { h: 3_600_000, m: 1000, s: 1000 };
  let ms = 0;
  for (const [, n, u] of text.matchAll(/(\d+)([hms])/g)) ms += Number(n) * unit[u];
  return ms;
}
