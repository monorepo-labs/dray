// Sample data for the screen /plugins (src/app/plugins/page.tsx).
// Mirror renders it with these values. Replace each null with realistic data shaped like the
// real thing (what the API, database or loader returns). `mirror fixtures show PlMBo` lists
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
  data?: Record<string, unknown>;
  /** What the route's loader returns. */
  loader?: unknown;
  /** The page's or component's props. */
  props?: Record<string, unknown>;
};

export default {
  requests: {
    "GET /repos/:slug": REPO,
    "GET /repos/monorepo-labs/dray": REPO,
    // src/lib/plugins.ts:31, the marketplace's published listing.
    "GET /dray-plugins/index.json": {
      version: 1,
      plugins: [
        {
          name: "cubicle",
          kind: "sandbox",
          title: "Cubicle",
          description: "Run tasks on Cubicle boxes.",
          author: "yogesharc",
          repo: "monorepo-labs/dray-plugin-cubicle",
          commit: "c079a88c6508cbe655cf83fbd69bbaec79856595",
          version: "1.0.0",
          icon: "https://raw.githubusercontent.com/monorepo-labs/dray-plugin-cubicle/c079a88c6508cbe655cf83fbd69bbaec79856595/icon.svg",
          installs: 4,
        },
      ],
    },
  },
} satisfies Fixture;
