/// Per session, the newest send not yet answered, and whether it left a task to
/// write to.
const newest = new Map<string, Promise<boolean>>();

/// Takes this send's place in its session's line. `ahead` settles once the send
/// before it has its answer: sent beside one carrying a screenshot this one
/// would arrive first, and beside the one starting the task it would reach a
/// server that has no such task yet (#2399). It answers `false` where that task
/// never started, so there is nothing to send to. `leave` must always be called.
export function lineUp(sessionId: string): { ahead: Promise<boolean>; leave: (hasTask: boolean) => void } {
  const ahead = newest.get(sessionId) ?? Promise.resolve(true);
  let answer: (hasTask: boolean) => void = () => {};
  const mine = new Promise<boolean>((resolve) => (answer = resolve));
  newest.set(sessionId, mine);
  return {
    ahead,
    leave: (hasTask) => {
      if (newest.get(sessionId) === mine) newest.delete(sessionId);
      answer(hasTask);
    },
  };
}
