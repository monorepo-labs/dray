// Sample data for the design C2 One at a time (frames/feed/stage-2.tsx), written by Mirror.
type Loose<T> = T extends string ? string : T extends number ? number : T extends boolean ? boolean : T extends Date ? Date | string | number : T extends (...args: any[]) => any ? T : T extends readonly (infer E)[] ? readonly Loose<E>[] : T extends object ? { readonly [K in keyof T]: Loose<T[K]> | (undefined extends T[K] ? null : never) } : T;
type Body<T> = Loose<T> | ((req: { method: string; url: string; params: Record<string, string>; body: unknown }) => Loose<T> | Promise<Loose<T>>) | { status: number; body: unknown };
type Returns<F> = F extends (...args: infer A) => infer R ? Loose<Awaited<R>> | ((...args: A) => R | Awaited<R>) : unknown;

type Fixture = {
  /** Route params: the dynamic segments. */
  params?: Record<string, string | string[] | null>;
  searchParams?: Record<string, string | null>;
  /** Pins it signed in or out, whatever the canvas's switch says. */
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
  invoke: {
    // src/lib/bots.ts:144 · returns Record<string, BotPreview>
    bot_previews: {
      "chat-developer": { text: "The export is ready for you to look at.", replies: 0 },
      "chat-marketer": { text: "The launch post is ready to read.", replies: 0 },
      "chat-ceo": { text: "December closed at $42.3k.", replies: 0 },
    },
    // src/lib/bots.ts:68 · returns Bot[]
    list_bots: [
      {
        id: "developer",
        name: "Developer",
        path: "/Users/me/.dray/bots/developer",
        created: "2026-01-10T09:00:00Z",
        avatar: { shape: "round", hue: 250, colour: "blue" },
      },
      {
        id: "marketer",
        name: "Marketer",
        path: "/Users/me/.dray/bots/marketer",
        created: "2026-01-10T09:00:00Z",
        avatar: { shape: "triangle", hue: 145, colour: "green" },
      },
      {
        id: "ceo",
        name: "CEO",
        path: "/Users/me/.dray/bots/ceo",
        created: "2026-01-10T09:00:00Z",
        avatar: { shape: "brain", hue: 25, colour: "red" },
      },
    ],
    // src/lib/bots.ts:110
    set_bot_auto_merge: null,
    // src/lib/bots.ts:60
    set_bot_order: null,
  },
  props: {
    open: 0,
  },
} satisfies Fixture;
