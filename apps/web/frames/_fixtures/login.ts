// Sample data for the screen /login (src/app/login/page.tsx).
// Mirror renders it with these values. Replace each null with realistic data shaped like the
// real thing (what the API, database or loader returns). `mirror fixtures show cilCr` lists
// what's still missing.

import { REPO } from "./_data";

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
    "src/lib/auth#LAST_METHOD_COOKIE"?: Returns<typeof import("../../src/lib/auth")["LAST_METHOD_COOKIE"]> | null;
    "src/lib/auth#emailSignIn"?: Returns<typeof import("../../src/lib/auth")["emailSignIn"]> | null;
  } & Record<string, unknown>;
  /** What the route's loader returns. */
  loader?: unknown;
  /** The page's or component's props. */
  props?: Record<string, unknown>;
};

export default {
  auth: "signed-out",
  searchParams: {},
  requests: { "GET /repos/:slug": REPO, "GET /repos/monorepo-labs/dray": REPO },
  data: {
    "src/lib/auth#LAST_METHOD_COOKIE": "dray.last_sign_in",
    "src/lib/auth#auth.api.getSession": async () => null,
    "src/lib/auth#emailSignIn": true,
  },
} satisfies Fixture;
