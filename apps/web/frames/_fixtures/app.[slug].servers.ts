// Sample data for the screen /app/[slug]/servers (src/app/app/[slug]/servers/page.tsx).
// Mirror renders it with these values. Replace each null with realistic data shaped like the
// real thing (what the API, database or loader returns). `mirror fixtures show hPteU` lists
// what's still missing.

import { LOADED_ORG, ORGS, POOL, query, SERVER_LINK_LIVE, SESSION } from "./_data";

type Loose<T> = T extends string ? string : T extends number ? number : T extends boolean ? boolean : T extends Date ? Date | string | number : T extends (...args: any[]) => any ? T : T extends readonly (infer E)[] ? readonly Loose<E>[] : T extends object ? { readonly [K in keyof T]: Loose<T[K]> | (undefined extends T[K] ? null : never) } : T;
type Body<T> = Loose<T> | ((req: { method: string; url: string; params: Record<string, string>; body: unknown }) => Loose<T> | Promise<Loose<T>>) | { status: number; body: unknown };
type Returns<F> = F extends (...args: infer A) => infer R ? Loose<Awaited<R>> | ((...args: A) => R | Awaited<R>) : unknown;

type Fixture = {
  /** Route params: the dynamic segments. */
  params?: Record<string, string | string[] | null>;
  searchParams?: Record<string, string | null>;
  /** Signed in or out whatever the canvas's switch says (`mirror fixtures auth`). */
  auth?: "signed-in" | "signed-out";
  /** The signed-in user and session, as the app's auth gives them (else the shared `_session.ts`). */
  session?: unknown;
  /** Responses by request, "METHOD /path" (`:param` matches any segment): the JSON body. */
  requests?: Record<string, unknown>;
  /** Tauri commands' answers, by command name: the value, or a function of its args. One left out answers empty (`[]`, `{}`, `""`, `0`, `false` or `null`, from its type). */
  invoke?: Record<string, unknown>;
  /** What server data functions return, by "module#export" (a member chain for objects). */
  data?: {
    "src/lib/db#pool"?: Returns<typeof import("../../src/lib/db")["pool"]> | null;
    "src/lib/link#SERVER_LINK_LIVE"?: Returns<typeof import("../../src/lib/link")["SERVER_LINK_LIVE"]> | null;
    "src/lib/session#listOrgs"?: Returns<typeof import("../../src/lib/session")["listOrgs"]> | null;
    "src/lib/session#loadOrg"?: Returns<typeof import("../../src/lib/session")["loadOrg"]> | null;
  } & Record<string, unknown>;
  /** What the route's loader returns. */
  loader?: unknown;
  /** The page's or component's props. */
  props?: Record<string, unknown>;
};

export default {
  auth: "signed-in",
  params: { slug: "okafor-labs" },
  session: SESSION,
  data: {
    "src/lib/db#pool": POOL,
    "src/lib/db#pool.query": query,
    "src/lib/session#listOrgs": ORGS,
    "src/lib/session#loadOrg": LOADED_ORG,
    "src/lib/link#SERVER_LINK_LIVE": SERVER_LINK_LIVE,
  },
} satisfies Fixture;
