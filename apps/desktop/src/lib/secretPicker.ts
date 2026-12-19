/// More saved secrets than this and the picker opens with a search field. The
/// iOS and Android pickers use the same number.
export const SECRET_SEARCH_AFTER = 6;

/// The saved names a search keeps, in their order. Every word must appear in
/// the name, case aside, and `_` counts as a space, so "github token" finds
/// GITHUB_TOKEN.
export function matchSecrets(names: readonly string[], query: string): string[] {
  const words = query.toLowerCase().split(/[\s_]+/).filter(Boolean);
  if (words.length === 0) return [...names];
  return names.filter((n) => {
    const name = n.toLowerCase();
    return words.every((w) => name.includes(w));
  });
}

/// Words that say what kind of secret, never whose, as the server's
/// `closest_name` reads them: two names sharing only these are not the same secret.
const KIND_WORDS = new Set(["TOKEN", "KEY", "API", "SECRET", "PAT", "PASSWORD", "ACCESS", "AUTH"]);
const SAME_WORD: Record<string, string> = { GH: "GITHUB", GL: "GITLAB", CF: "CLOUDFLARE", PASS: "PASSWORD", PW: "PASSWORD", PWD: "PASSWORD" };

function wordsOf(name: string): Set<string> {
  return new Set(
    name
      .split("_")
      .filter(Boolean)
      .map((w) => SAME_WORD[w.toUpperCase()] ?? w.toUpperCase()),
  );
}

/// How near `saved` reads to `asked`: their shared words over all their
/// words, or 0 where they share none that says whose it is. Looser than the
/// server's pick, which wants half, since this only orders a menu.
export function nearness(asked: string, saved: string): number {
  const a = wordsOf(asked);
  const b = wordsOf(saved);
  const shared = [...a].filter((w) => b.has(w));
  if (!shared.some((w) => !KIND_WORDS.has(w))) return 0;
  return shared.length / new Set([...a, ...b]).size;
}

/// The vault menu's rows split into Likely, nearest first, and the rest in
/// the order given. A tie keeps the order given, so the card's own machine
/// stays ahead of another.
export function splitLikely<T extends { name: string }>(asked: string, rows: readonly T[]): { likely: T[]; rest: T[] } {
  const scored = rows.map((row, i) => ({ row, i, score: nearness(asked, row.name) }));
  const likely = scored
    .filter((s) => s.score > 0)
    .sort((x, y) => y.score - x.score || x.row.name.length - y.row.name.length || x.i - y.i)
    .map((s) => s.row);
  return { likely, rest: rows.filter((r) => !likely.includes(r)) };
}
