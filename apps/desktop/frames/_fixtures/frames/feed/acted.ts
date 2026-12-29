// Sample data for the design A2 After you act (frames/feed/acted-2.tsx), written by Mirror.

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
    bot_previews: {},
    list_bots: [],
    set_bot_auto_merge: null,
    set_bot_order: null,
  },
  props: {},
} satisfies Fixture;
