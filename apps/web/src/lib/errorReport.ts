// What an error report may carry, for the browser and the server alike: closed
// tags and frames of our own bundle, never a message, a body, an address's
// ids or anyone's name. A route is reported as the pattern it matched, so
// `/app/acme/servers` leaves as `/app/[slug]/servers`, and a path matching no
// route leaves as `other`. No imports, so `node --test` can load it as is.

/// Every page and API route under `src/app`, as Next names its pattern. A test
/// holds this to the files, so a new route can't report as `other` unnoticed.
export const ROUTES = [
  "/",
  "/app",
  "/app/account",
  "/app/new",
  "/app/[slug]",
  "/app/[slug]/members",
  "/app/[slug]/servers",
  "/app/[slug]/settings",
  "/changelog",
  "/changelog.json",
  "/cloud/done/[[...bought]]",
  "/connect",
  "/connect/code",
  "/connect/login",
  "/connect/refused",
  "/download",
  "/faq",
  "/help",
  "/link",
  "/login",
  "/plugins",
  "/support",
  "/thank-you",
  "/vs",
  "/vs/[slug]",
  "/api/app/authorize",
  "/api/app/cloud",
  "/api/app/cloud/bots",
  "/api/app/cloud/bots/checkout",
  "/api/app/cloud/bots/credits",
  "/api/app/cloud/bots/manage",
  "/api/app/cloud/machines",
  "/api/app/cloud/machines/[id]",
  "/api/app/cloud/machines/[id]/resume",
  "/api/app/cloud/orgs/[org]/github",
  "/api/app/cloud/orgs/[org]/github/[login]",
  "/api/app/cloud/orgs/[org]/projects/[owner]/[repo]",
  "/api/app/cloud/orgs/[org]/projects/[owner]/[repo]/build",
  "/api/app/cloud/orgs/[org]/projects/[owner]/[repo]/env",
  "/api/app/me",
  "/api/app/sign-in-methods",
  "/api/app/token",
  "/api/auth/[...all]",
  "/api/billing/dodo",
  "/api/cloud/archived",
  "/api/cloud/github/repo-token",
  "/api/cloud/github/token",
  "/api/cloud/heartbeat",
  "/api/cloud/resume",
  "/api/cloud/sweep",
  "/api/cloud/wake",
  "/api/download-link",
  "/api/link",
  "/api/link/server",
  "/api/link/token",
  "/.well-known/oauth-authorization-server/[[...issuer]]",
  "/api/mcp/assistants",
  "/api/mcp/assistants/[id]",
  "/api/mcp/device",
  "/api/mcp/device/token",
  "/api/mcp/session",
  "/api/mcp/ticket",
  "/api/push/phone",
  "/api/push/register",
  "/api/push/send",
  "/api/sandbox-connections",
  "/api/sandbox-connections/[provider]",
  "/api/sandbox-connections/[provider]/oauth",
  "/api/sandbox-connections/[provider]/oauth/callback",
  "/api/sandbox-connections/[provider]/test",
] as const;

const split = (path: string) => path.split("/").filter(Boolean);

/// Static segments first, so `/app/account` wins over `/app/[slug]`.
const BY_SPECIFICITY = ROUTES.map((route) => ({ route, parts: split(route) })).sort(
  (a, b) => a.parts.filter((p) => p.startsWith("[")).length - b.parts.filter((p) => p.startsWith("[")).length,
);

function matches(pattern: string[], path: string[]): boolean {
  for (let i = 0; i < pattern.length; i++) {
    const part = pattern[i];
    if (part.startsWith("[[...")) return true;
    if (part.startsWith("[...")) return path.length > i;
    if (i >= path.length) return false;
    if (!part.startsWith("[") && part !== path[i]) return false;
  }
  return pattern.length === path.length;
}

/// The route a path matched, with its ids and slugs left as Next names them,
/// or `other` for one no route serves: a 404's path is whatever was typed.
export function routePattern(path: string): string {
  const parts = split(path.split(/[?#]/)[0]);
  return BY_SPECIFICITY.find((r) => matches(r.parts, parts))?.route ?? "other";
}

/// Next's own `routePath` (`/app/[slug]/servers/page`, `/api/link/route`)
/// cut to the pattern, falling back on the request's path. Only a known
/// route passes: the file path is ours, but a pattern outside the list says
/// nothing a reader of the report could act on.
export function serverRoute(routePath: string | undefined, path: string): string {
  const cut = routePath
    ?.replace(/\/\([^/]*\)/g, "")
    .replace(/\/(?:page|route)$/, "")
    .replace(/^$/, "/");
  return cut && (ROUTES as readonly string[]).includes(cut) ? cut : routePattern(path);
}

const CHUNK = String.raw`(https?:\/\/[^/\s()]+)\/_next\/static\/([\w.\-/[\]]+\.js):(\d+):(\d+)`;
/// V8's `at name (url)` or bare `at url`, and WebKit's and Firefox's
/// `name@url`, each the whole line: a URL inside an error's message, on the
/// stack's first line, is no frame.
const V8_FRAME = new RegExp(String.raw`^\s*at\s+(?:(.*?)\s+\()?${CHUNK}\)?\s*$`);
const AT_FRAME = new RegExp(String.raw`^\s*([^\s@]*)@${CHUNK}\s*$`);
const NAME = /^(?:async\s+|new\s+)?([\w$.]{1,60})(?:\s+\[as [\w$]+\])?$/;

/// `name@file:line:col` for frames of chunks `origin` served from its own
/// `/_next/static/`: at most eight, every other frame dropped. Another site's
/// Next build has the same paths, so the origin is what makes a chunk ours.
export function ownFrames(stack: string, origin: string): string[] {
  const frames: string[] = [];
  for (const line of stack.split("\n")) {
    const at = V8_FRAME.exec(line) ?? AT_FRAME.exec(line);
    if (!at || at[2] !== origin) continue;
    const name = NAME.exec(at[1] ?? "")?.[1] ?? "";
    frames.push(`${name}@${at[3]}:${at[4]}:${at[5]}`);
    if (frames.length === 8) break;
  }
  return frames;
}

const BUILT_IN: Record<string, string> = {
  Error: "error",
  TypeError: "type_error",
  RangeError: "range_error",
  ReferenceError: "reference_error",
  SyntaxError: "syntax_error",
  URIError: "uri_error",
  EvalError: "eval_error",
  AggregateError: "aggregate_error",
  // pg's, for a query Postgres refused, and Better Auth's, for one of its
  // calls answering an error status.
  DatabaseError: "database_error",
  APIError: "auth_api_error",
};

/// What was thrown, by its class alone: a built-in, one of two library
/// classes worth telling apart, `other_error` for any other class.
export function thrownKind(value: unknown): string {
  if (typeof value === "string") return "string";
  if (typeof DOMException !== "undefined" && value instanceof DOMException) {
    return value.name === "AbortError" ? "abort" : value.name === "TimeoutError" ? "timeout" : "dom_exception";
  }
  if (value instanceof Error) return BUILT_IN[value.constructor?.name] ?? "other_error";
  return "other";
}

/// A code the error carries, where it is shaped like one: a Postgres
/// SQLSTATE (`23505`) or a Node system code (`ECONNREFUSED`,
/// `ERR_INVALID_URL`), read off the error or the cause `fetch failed` wraps.
export function errorCode(value: unknown): string | null {
  const code = (v: unknown) => {
    const c = (v as { code?: unknown } | null)?.code;
    return typeof c === "string" && /^(?:[0-9A-Z]{5}|E[A-Z]{2,20}|ERR_[A-Z_]{1,40})$/.test(c) ? c : null;
  };
  return code(value) ?? code((value as { cause?: unknown } | null)?.cause);
}

const METHODS = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]);

export function methodTag(method: string): string {
  const upper = method.toUpperCase();
  return METHODS.has(upper) ? upper : "other";
}

const ROUTE_TYPES = new Set(["render", "route", "action", "proxy"]);

export function routeTypeTag(type: string | undefined): string {
  return type && ROUTE_TYPES.has(type) ? type : "other";
}

export function stackOf(value: unknown): string {
  const stack = (value as { stack?: unknown } | null)?.stack;
  return typeof stack === "string" ? stack : "";
}

/// A key PostHog's SDK fills from the address on every capture: `$current_url`,
/// `$pathname`, `$host`, `$referrer`, `$session_entry_url`, `$prev_pageview_*`,
/// campaign and click ids. Matched by shape, since a version bump adds more.
const ADDRESS_KEY = /url|path|host|referr|title|search|query|hash|utm|clid|campaign|location|person_info/i;

/// An address of a page or route whose query is a way in: a code to approve,
/// a sign-in under way, or `next`, which holds either.
const SIGN_IN_ADDRESS = /^((?:https?:\/\/[^/?#]+)?\/(?:api|app|connect|link|login)(?:\/[^?#]*)?)[?#].*$/s;

/// `value` with the query of every such address in it cut, however deep: the
/// SDK repeats the page's own as the session's first, the referrer and more.
function withoutSecrets(value: unknown): unknown {
  if (typeof value === "string") return value.replace(SIGN_IN_ADDRESS, "$1");
  if (Array.isArray(value)) return value.map(withoutSecrets);
  if (value === null || typeof value !== "object" || value instanceof Date) return value;
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, withoutSecrets(inner)]));
}

/// An event as it leaves the browser. An `error` loses the SDK's address
/// properties and person updates, since the address holds the org slug and a link
/// code the report's own `route` leaves out. Every other event keeps its
/// addresses, bar the query of a page that signs someone in.
export function scrubEvent<E extends { event: string; properties: Record<string, unknown>; $set?: unknown; $set_once?: unknown }>(captured: E): E {
  if (captured.event !== "error") return withoutSecrets(captured) as E;
  const properties = Object.fromEntries(Object.entries(captured.properties).filter(([key]) => !ADDRESS_KEY.test(key)));
  const { $set: _set, $set_once: _setOnce, ...rest } = captured;
  return { ...rest, properties } as E;
}
