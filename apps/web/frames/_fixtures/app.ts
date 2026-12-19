// Sample data for the screen /app (src/app/app/page.tsx).
// Mirror renders it with these values. Replace each null with realistic data shaped like the
// real thing (what the API, database or loader returns). `mirror fixtures show ybmJH` lists
// what's still missing.

import { ORGS, SESSION } from "./_data";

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
    "src/lib/auth#assignUsername"?: Returns<typeof import("../../src/lib/auth")["assignUsername"]> | null;
    "src/lib/auth#createPersonalOrg"?: Returns<typeof import("../../src/lib/auth")["createPersonalOrg"]> | null;
    "src/lib/session#listOrgs"?: Returns<typeof import("../../src/lib/session")["listOrgs"]> | null;
    "src/lib/session#requireSession"?: Returns<typeof import("../../src/lib/session")["requireSession"]> | null;
  } & Record<string, unknown>;
  /** What the route's loader returns. */
  loader?: unknown;
  /** The page's or component's props. */
  props?: Record<string, unknown>;
};

export default {
  auth: "signed-in",
  data: {
    "src/lib/auth#assignUsername": async () => undefined,
    "src/lib/auth#createPersonalOrg": async () => ({ id: ORGS[1].id, slug: ORGS[1].slug }),
    "src/lib/session#listOrgs": ORGS,
    "src/lib/session#requireSession": SESSION,
  },
} satisfies Fixture;
