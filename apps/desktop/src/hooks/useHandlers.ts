import { useInsertionEffect, useState, useRef } from "react";

type Handlers = Record<string, (...args: never[]) => unknown>;

/// `handlers` with identities that never change, each call running the newest
/// render's version. For a memoised child: it skips a redraw, and a click on
/// what it left alone still acts on the state of now.
///
/// The names are read once, so pass the same ones every render. For events
/// only, never to call while rendering: the newest version lands on commit.
export function useHandlers<T extends Handlers>(handlers: T): T {
  const latest = useRef(handlers);
  useInsertionEffect(() => {
    latest.current = handlers;
  });
  const [stable] = useState(
    () =>
      Object.fromEntries(
        Object.keys(handlers).map((name) => [name, (...args: never[]) => latest.current[name](...args)]),
      ) as T,
  );
  return stable;
}
