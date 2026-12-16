// The browser's half of error reports: uncaught throws and rejections, and
// what the error boundaries caught. Each goes to PostHog as `error` under the
// visitor's existing anonymous id, by where it broke, never what it said.

import { ownFrames, routePattern, stackOf, thrownKind } from "@/lib/errorReport";
import { posthog } from "@/lib/posthog";

type Kind = "uncaught" | "rejection" | "render";

/// A throw that repeats on every click or render is one failure, and a page
/// failing in a loop stops at twenty.
const reported = new Set<string>();

/// Logged in `next dev` rather than sent, so a local run shows exactly what
/// would leave; sent only where PostHog was started.
function send(props: Record<string, unknown>) {
  const signature = JSON.stringify(props);
  if (reported.has(signature) || reported.size >= 20) return;
  reported.add(signature);
  if (process.env.NODE_ENV === "development") console.info("[error report]", JSON.stringify({ event: "error", properties: props }));
  else if (process.env.NEXT_PUBLIC_POSTHOG_KEY) posthog.capture("error", props);
}

function report(kind: Kind, value: unknown, frames: string[], extra: Record<string, unknown> = {}) {
  send({ kind, thrown: thrownKind(value), frames, route: routePattern(location.pathname), ...extra });
}

/// What an `error.tsx` or `global-error.tsx` caught.
export function reportRenderError(boundary: "route" | "global", error: unknown) {
  report("render", error, ownFrames(stackOf(error), location.origin), { boundary });
}

/// Listens once, from `instrumentation-client.ts`. An uncaught throw with no
/// frame of ours is an extension's or another script's, or a ResizeObserver
/// notice, and is left alone. A rejection often has no stack at all, so it is
/// reported either way.
export function startErrorReports() {
  window.addEventListener("error", (e) => {
    const frames = ownFrames(stackOf(e.error), location.origin);
    const at = frames.length ? frames : ownFrames(`@${e.filename}:${e.lineno}:${e.colno}`, location.origin);
    if (at.length) report("uncaught", e.error, at);
  });
  window.addEventListener("unhandledrejection", (e) => report("rejection", e.reason, ownFrames(stackOf(e.reason), location.origin)));
}
