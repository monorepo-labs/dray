import type { Instrumentation } from "next";

import { errorCode, methodTag, routeTypeTag, serverRoute, thrownKind } from "@/lib/errorReport";

/// PostHog's capture endpoint, the same US project `next.config.ts` proxies.
const CAPTURE = "https://us.i.posthog.com/i/v0/e/";

/// A visitor's PostHog id, read off the cookie `posthog-js` keeps, so a page
/// that failed server-side joins that visitor's page views. Only a uuid
/// passes. A call from the app or a server carries none and goes under one
/// shared id, which is no person's.
function anonymousId(cookie: string | string[] | undefined): string {
  const header = Array.isArray(cookie) ? cookie.join("; ") : (cookie ?? "");
  const value = /(?:^|;\s*)ph_[\w-]+_posthog=([^;]+)/.exec(header)?.[1];
  try {
    const id = value && JSON.parse(decodeURIComponent(value)).distinct_id;
    if (typeof id === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id)) return id;
  } catch {}
  return "site-server";
}

/// A throw nothing on the server caught, as closed tags: the route's pattern,
/// the method, the error's class and code. Never its message, the request's
/// body, headers or address. Next answers every one of these with a 500.
export const onRequestError: Instrumentation.onRequestError = async (error, request, context) => {
  const properties = {
    kind: "request",
    source: "site_server",
    route: serverRoute(context.routePath, request.path),
    route_type: routeTypeTag(context.routeType),
    method: methodTag(request.method),
    status_class: "5xx",
    thrown: thrownKind(error),
    code: errorCode(error),
    $process_person_profile: false,
  };
  const event = { event: "error", distinct_id: anonymousId(request.headers.cookie), properties };
  if (process.env.NODE_ENV === "development") return console.info("[error report]", JSON.stringify(event));
  const key = process.env.NEXT_PUBLIC_POSTHOG_KEY;
  if (!key) return;
  // A wrong key or a PostHog outage would otherwise silence every report. The
  // warning is fixed text plus a status: the report itself never reaches a log.
  try {
    const answer = await fetch(CAPTURE, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ api_key: key, ...event }),
      signal: AbortSignal.timeout(3000),
    });
    if (!answer.ok) console.warn(`error report: PostHog answered ${answer.status}`);
  } catch {
    console.warn("error report: PostHog unreachable");
  }
};
