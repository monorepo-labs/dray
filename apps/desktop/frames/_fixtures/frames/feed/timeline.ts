// Sample data for the design A2 Timeline (frames/feed/timeline-2.tsx), written by Mirror.
type Loose<T> = T extends string ? string : T extends number ? number : T extends boolean ? boolean : T extends Date ? Date | string | number : T extends (...args: any[]) => any ? T : T extends readonly (infer E)[] ? readonly Loose<E>[] : T extends object ? { readonly [K in keyof T]: Loose<T[K]> | (undefined extends T[K] ? null : never) } : T;
type Body<T> = Loose<T> | ((req: { method: string; url: string; params: Record<string, string>; body: unknown }) => Loose<T> | Promise<Loose<T>>) | { status: number; body: unknown };
type Returns<F> = F extends (...args: infer A) => infer R ? Loose<Awaited<R>> | ((...args: A) => R | Awaited<R>) : unknown;

type Fixture = {
  params?: Record<string, string | string[] | null>;
  searchParams?: Record<string, string | null>;
  auth?: "signed-in" | "signed-out";
  session?: unknown;
  requests?: Record<string, unknown>;
  invoke?: Record<string, unknown>;
  data?: Record<string, unknown>;
  loader?: unknown;
  props?: Record<string, unknown>;
};

export default {
  invoke: {
    bot_previews: {
      "chat-developer": { text: "The export is ready for you to look at.", replies: 2 },
      "chat-marketer": { text: "The launch post is ready to read.", replies: 0 },
      "chat-ceo": { text: "December closed at $42.3k.", replies: 1 },
    },
    list_bots: [
      { id: "developer", name: "Developer", path: "/Users/me/.dray/bots/developer", created: "2026-01-01T00:00:00Z", avatar: { shape: "round", hue: 250, colour: "blue" } },
      { id: "marketer", name: "Marketer", path: "/Users/me/.dray/bots/marketer", created: "2026-01-01T00:00:00Z", avatar: { shape: "triangle", hue: 145, colour: "green" } },
      { id: "ceo", name: "CEO", path: "/Users/me/.dray/bots/ceo", created: "2026-01-01T00:00:00Z", avatar: { shape: "brain", hue: 25, colour: "red" } },
    ],
    set_bot_auto_merge: null,
    set_bot_order: null,
  },
  props: {},
} satisfies Fixture;
