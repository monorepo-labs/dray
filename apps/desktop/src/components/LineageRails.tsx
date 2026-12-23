/// A nested row's lineage, drawn as rails: the row elbows onto its parent's,
/// and an ancestor's carries straight through to the last row of its subtree.
/// Absolutely placed, so the row must be `relative`. Aria-hidden and never a
/// target — it is a picture of the list's own shape, and a screen reader reads
/// the rows in the order they are drawn anyway.
///
/// Painted opaque (`.lineage-rail` in App.css), so a joint where two pieces
/// meet draws no brighter than the rail.
export default function LineageRails({
  depth,
  guides,
  opens,
  railX,
  step,
  elbow,
  mid = "50%",
  clear = 0,
  on,
}: {
  /// Levels below the top; 0 draws no connector at all.
  depth: number;
  /// Per level above this row, whether that ancestor's line carries on below
  /// it. The last one is the parent's.
  guides: readonly boolean[];
  /// Rows of its own follow it, so its own rail starts at its centre.
  opens: boolean;
  /// The top level's rail, in px from the row's left edge.
  railX: number;
  /// One level of nesting, in px.
  step: number;
  /// How far the horizontal reaches before the row's content starts.
  elbow: number;
  /// Where the elbow meets the row, from its top: its centre unless the row
  /// grows a second line under its first.
  mid?: number | string;
  /// How far below `mid` this row's own rail starts, past an icon it would
  /// otherwise cross: the rail is opaque.
  clear?: number;
  /// The surface under the rows, which the rail's opaque fill is mixed over.
  on: "frame" | "sheet";
}) {
  // The rail this row elbows onto is its parent's, one step to the left of the
  // one it opens for its own children.
  const ownRail = railX + (depth - 1) * step;
  const parentCarriesOn = guides[depth - 1] ?? false;
  const under = { "--rail-under": on === "frame" ? "var(--surface-frame)" : "var(--surface-sheet)" } as React.CSSProperties;
  return (
    <>
      {/* One pass-through per ancestor above this row's own parent whose line
          is still open, each on its own column. */}
      {guides.slice(0, -1).map(
        (open, level) =>
          open && (
            <span
              key={level}
              aria-hidden
              className="pointer-events-none absolute top-0 -bottom-px w-px lineage-rail"
              style={{ ...under, left: railX + level * step }}
            />
          ),
      )}

      {depth > 0 && (
        <>
          {/* Stops at the elbow unless the parent's rail carries on below —
              never a full-height line with the corner drawn over half of it.
              Rows may sit in a `gap-px` column, so a piece that carries on has
              to reach 1px past its own bottom edge or the rail reads dashed. */}
          <span
            aria-hidden
            className="pointer-events-none absolute top-0 w-px lineage-rail"
            style={{ ...under, left: ownRail, height: parentCarriesOn ? "calc(100% + 1px)" : mid }}
          />
          {/* Square corner, started one pixel clear of the vertical's own
              column. */}
          <span
            aria-hidden
            className="pointer-events-none absolute h-px lineage-rail"
            style={{ ...under, left: ownRail + 1, top: mid, width: elbow - 5 }}
          />
        </>
      )}

      {/* The rail this row opens for the rows under it, from its own centre
          down, or from under its icon. Without it a parent's line would start
          a row late. */}
      {opens && (
        <span
          aria-hidden
          className="pointer-events-none absolute -bottom-px w-px lineage-rail"
          style={{ ...under, left: railX + depth * step, top: `calc(${typeof mid === "number" ? `${mid}px` : mid} + ${clear}px)` }}
        />
      )}
    </>
  );
}
