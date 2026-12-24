/// Which worktree removals may go out, by session.
///
/// A second press while git works is refused, and so is one on the row as it
/// stood when the removal landed: React retires that row's button a frame
/// later, and the server answers it with "not running in a worktree", which
/// reads as a cleanup that failed. A task given its worktree back holds a newer
/// row, so it may be asked for again.
export function worktreeClaims<Row extends object>() {
  const claims = new Map<string, { landed: boolean; row?: Row }>();
  return {
    /// Whether the removal may go out, claiming it when it may.
    claim(sessionId: string, row: Row | undefined): boolean {
      const held = claims.get(sessionId);
      if (held && (!held.landed || held.row === row)) return false;
      claims.set(sessionId, { landed: false });
      return true;
    },
    /// The removal went through while `row` was on screen.
    land(sessionId: string, row: Row | undefined) {
      claims.set(sessionId, { landed: true, row });
    },
    /// The removal was refused, so it may be asked for again.
    release(sessionId: string) {
      claims.delete(sessionId);
    },
  };
}
