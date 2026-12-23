/// How many rows share a chunk. WebKit restyles every row laid beside one that
/// comes or goes, each time, which froze the window on a turn of a thousand
/// calls. A parked chunk leaves layout whole, so it costs one row there, and
/// showing or hiding it is one change rather than one per row.
export const CHUNK_ROWS = 32;

export type Chunk = { id: number; from: number; to: number };

/// Cuts the rows into chunks. A row stays in the chunk it was first `given`,
/// or it would mount again and shut what the reader opened in it. The first cut
/// falls on `newest`, so the rows shown do not mount older ones with them.
export function cutChunks(given: Map<string, number>, keys: string[], newest: number): Chunk[] {
  const ids = keys.map((key) => given.get(key));
  const known = ids.findIndex((id) => id !== undefined);
  const first = known < 0 ? newest : known;
  let last = ids.length - 1;
  while (last >= 0 && ids[last] === undefined) last--;
  let top = Math.max(-1, ...new Set(given.values()));
  // Older rows, read in above.
  for (let i = first - 1; i >= 0; i--) ids[i] = (first - 1 - i) % CHUNK_ROWS === 0 ? ++top : ids[i + 1];

  const chunks: Chunk[] = [];
  keys.forEach((key, i) => {
    const chunk = chunks[chunks.length - 1];
    // One between two others is a group they made, and stays among them.
    const joins = chunk && i > first && (i < last || chunk.to - chunk.from < CHUNK_ROWS);
    const id = ids[i] ?? (joins ? chunk.id : ++top);
    given.set(key, id);
    if (chunk?.id === id) chunk.to = i + 1;
    else chunks.push({ id, from: i, to: i + 1 });
  });
  return chunks;
}
