/// How many rows share a chunk. WebKit restyles every row laid beside one that
/// comes or goes, each time, which froze the window on a turn of a thousand
/// calls. A parked chunk leaves layout whole, so it costs one row there, and
/// showing or hiding it is one change rather than one per row.
export const CHUNK_ROWS = 32;

export type Chunk = { id: number; from: number; to: number };

/// Which chunk each row of the last cut is in, and the last id handed out.
export type Cut = { ids: Map<string, number>; top: number };

export const newCut = (): Cut => ({ ids: new Map(), top: -1 });

/// Cuts the rows into chunks. A row stays in the chunk the last cut had it in,
/// or it would mount again and shut what the reader opened in it. The first cut
/// falls on `newest`, so the rows shown do not mount older ones with them.
export function cutChunks(cut: Cut, keys: string[], newest: number): Chunk[] {
  const ids = keys.map((key) => cut.ids.get(key));
  const known = ids.findIndex((id) => id !== undefined);
  const first = known < 0 ? newest : known;
  let last = ids.length - 1;
  while (last >= 0 && ids[last] === undefined) last--;
  // Older rows, read in above.
  for (let i = first - 1; i >= 0; i--) ids[i] = (first - 1 - i) % CHUNK_ROWS === 0 ? ++cut.top : ids[i + 1];

  // Only these rows: one gone into a group can come back when the group splits,
  // among rows that have since moved to another chunk.
  cut.ids.clear();
  const chunks: Chunk[] = [];
  keys.forEach((key, i) => {
    const chunk = chunks[chunks.length - 1];
    // One between two others is a group they made, and stays among them.
    const joins = chunk && i > first && (i < last || chunk.to - chunk.from < CHUNK_ROWS);
    const id = ids[i] ?? (joins ? chunk.id : ++cut.top);
    cut.ids.set(key, id);
    if (chunk?.id === id) chunk.to = i + 1;
    else chunks.push({ id, from: i, to: i + 1 });
  });
  return chunks;
}
