import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentEvent } from "@/types/events";

const invoke = vi.fn(async (..._args: unknown[]): Promise<unknown> => null);
const connected = new Set<string>();

vi.mock("@/lib/transport", () => ({ invoke: (...args: unknown[]) => invoke(...args), serverOfSession: () => "box" }));
vi.mock("@/lib/servers", () => ({ serverConnected: (id: string) => connected.has(id), onServerConnected: () => () => {} }));
vi.mock("@/lib/boat", () => ({ wakeIfAsleep: async () => false }));

const { messageOver, messageUnsure, notLanded, resetLostSends, sendTick, sendingMessage, startOnce, unsureStart } =
  await import("@/lib/lostSends");
type Unsent = Parameters<typeof notLanded>[1];
type Queued = { id: string; text: string };

const LOST = "lost the connection to box";
const prompt = (id: string, text: string, images = 0) =>
  ({ id, payload: { type: "user_message", text, images: Array(images).fill({}), from: null } }) as unknown as AgentEvent;

beforeEach(() => {
  resetLostSends();
  invoke.mockReset();
  connected.clear();
  connected.add("box");
  vi.useRealTimers();
});

const words = (text: string, files: string[] = [], more: Partial<Unsent> = {}): Unsent => ({
  text,
  files,
  replyTo: null,
  ...more,
});
let rows = 0;
/// A message to `s` that went out and came to `error`.
const lose = (sent: Unsent, held: string[] = [], queued: Queued[] = [], error = "s is not connected") => {
  const row = `row${rows++}`;
  sendingMessage("s", row, sent, sendTick(), held, queued);
  messageOver("s", row, error);
};
/// Two sent before either came back.
const loseBoth = (one: Unsent, two: Unsent, error = "s is not connected") => {
  const at = sendTick();
  sendingMessage("s", "one", one, at, []);
  sendingMessage("s", "two", two, at, []);
  for (const row of ["one", "two"]) messageOver("s", row, error);
};
/// What of `sent` goes out, by what the server holds.
const rest = async (sent: Unsent, logged: AgentEvent[], queued: Queued[] = []) => {
  const { text, files } = await notLanded("s", sent, sendTick(), async () => ({ queued, logged }));
  return [text, ...files].join("|");
};

describe("a message whose reply was lost", () => {
  it("is asked after only where the server never answered", () => {
    const unsure = (text: string) => messageUnsure("s", words(text), sendTick());
    lose(words("hi"));
    expect(unsure("other")).toBe(false);
    expect(unsure("hi")).toBe(true);
    resetLostSends();
    lose(words("hi"), [], [], "This task is settled.");
    expect(unsure("hi")).toBe(false);
    sendingMessage("s", "r", words("hi"), sendTick(), []);
    expect(unsure("hi"), "while it is out").toBe(false);
    messageOver("s", "r");
    expect(unsure("hi")).toBe(false);
  });

  it("landed where the log holds it after what was held, or the queue does", async () => {
    const q1 = { id: "q1", text: "ok" };
    const sent = async (logged: AgentEvent[], queued: Queued[] = []) => {
      resetLostSends();
      lose(words("ok"), ["old"], [q1]);
      return rest(words("ok"), logged, queued);
    };
    expect(await sent([prompt("old", "ok")])).toBe("ok");
    expect(await sent([prompt("old", "ok"), prompt("new", "ok")], [q1])).toBe("");
    expect(await sent([prompt("old", "ok"), prompt("q1 sent", "ok")]), "the older one, sent meanwhile").toBe("ok");
    expect(await sent([prompt("old", "ok"), prompt("q1 sent", "ok"), prompt("new", "ok")])).toBe("");
    expect(await sent([prompt("old", "ok"), prompt("new", "ok then")])).toBe("ok");
    expect(await sent([], [q1])).toBe("ok");
    expect(await sent([], [{ id: "q2", text: "ok" }])).toBe("");
  });

  it("with a file attached is known by its words and the file beside them", async () => {
    const sent = async (text: string, file: string, logged: AgentEvent) => {
      resetLostSends();
      lose(words(text, [`/${file}`]));
      return rest(words(text, [`/${file}`]), [logged]);
    };
    expect(await sent("look", "a.png", prompt("n", "look"))).toBe("look|/a.png");
    expect(await sent("look", "a.png", prompt("n", "look", 1))).toBe("");
    expect(await sent("look", "a.txt", prompt("n", "look\n@/up/a.txt"))).toBe("");
    expect(await sent("look", "a.txt", prompt("n", "look at a.txt"))).toBe("look|/a.txt");
    expect(await sent("", "a.txt", prompt("n", "@/up/a.txt"))).toBe("");
    expect(await sent("", "a.txt", prompt("n", "something else"))).toBe("|/a.txt");
    expect(await sent("", "a.png", prompt("n", "", 1))).toBe("");
  });

  it("sends only what was typed since, where it landed", async () => {
    const replyTo = { eventId: "e", text: "quoted" } as Unsent["replyTo"];
    lose(words("lost\ntwo lines", ["/a.txt"], { replyTo }));
    const sent = words("typed since\nlost\ntwo lines", ["/b.txt", "/a.txt"], { replyTo });
    const left = await notLanded("s", sent, sendTick(), async () => ({
      queued: [],
      logged: [prompt("n", "lost\ntwo lines\n@/up/a.txt")],
    }));
    expect(left).toEqual(words("typed since", ["/b.txt"]));
  });

  it("goes with what was typed since where it did not land, or was edited", async () => {
    lose(words("fix it"));
    expect(await rest(words("new\nfix it"), [])).toBe("new\nfix it");
    expect(await rest(words("new\nfix it now"), [prompt("n", "fix it")])).toBe("new\nfix it now");
  });

  it("is told from another lost with it, the same words twice included", async () => {
    loseBoth(words("one"), words("two"));
    expect(await rest(words("one\ntwo"), [prompt("n", "one")])).toBe("two");
    resetLostSends();
    loseBoth(words("go"), words("go"));
    expect(await rest(words("go\ngo"), [prompt("n", "go")])).toBe("go");
    resetLostSends();
    loseBoth(words("go"), words("go"));
    expect(await rest(words("go\ngo"), [prompt("n", "go"), prompt("m", "go")])).toBe("");
  });

  it("is forgotten once a later one left without its words", () => {
    lose(words("lost"));
    lose(words("typed instead"));
    expect(messageUnsure("s", words("lost"), sendTick())).toBe(false);
  });

  it("keeps a button's prompt apart from typed words", async () => {
    lose(words("typed"));
    lose(words("Commit this", [], { pressed: true }));
    expect(messageUnsure("s", words("Commit this"), sendTick()), "never in the composer").toBe(false);
    expect(await rest(words("Commit this", [], { pressed: true }), [prompt("n", "Commit this")])).toBe("");
    expect(await rest(words("typed"), [prompt("n", "typed")]), "which the button did not empty").toBe("");
  });

  it("is waited for a moment where it may still be landing", async () => {
    vi.useFakeTimers();
    lose(words("slow"), [], [], LOST);
    let logged: AgentEvent[] = [];
    const left = notLanded("s", words("slow"), sendTick(), async () => ({ queued: [], logged }));
    await vi.advanceTimersByTimeAsync(3000);
    logged = [prompt("n", "slow")];
    await vi.advanceTimersByTimeAsync(1000);
    expect((await left).text).toBe("");
    lose(words("gone"), [], [], LOST);
    const again = notLanded("s", words("gone"), sendTick(), async () => ({ queued: [], logged: [] }));
    await vi.advanceTimersByTimeAsync(11_000);
    expect((await again).text).toBe("gone");
  });
});

describe("words the server is asked after in vain", () => {
  it("are asked after again whole, the ones already found too", async () => {
    vi.useFakeTimers();
    loseBoth(words("one"), words("two"), LOST);
    const both = words("one\ntwo");
    let reads = 0;
    const logged = [prompt("n", "one")];
    const failed = notLanded("s", both, sendTick(), async () => {
      if (reads++) throw new Error(LOST);
      return { queued: [], logged };
    }).catch((e) => String(e));
    await vi.advanceTimersByTimeAsync(2000);
    expect(await failed).toContain(LOST);
    await vi.advanceTimersByTimeAsync(11_000);
    expect(await rest(both, logged)).toBe("two");
    expect(messageUnsure("s", words("one"), sendTick()), "forgotten once told").toBe(false);
  });
});

describe("a start whose reply was lost", () => {
  const start = (send: (id: string) => Promise<unknown>, words = "w") => startOnce("issue", words, "box", send);
  let lost = "";
  const loseStart = () =>
    start((id) => {
      lost = id;
      return Promise.reject(LOST);
    }).catch((e) => e);

  it("opens the task it made rather than making another", async () => {
    await loseStart();
    const made = { sessionId: lost, status: "in_progress", events: [prompt("p", "w")] };
    invoke.mockResolvedValueOnce(made);
    const send = vi.fn(async () => "second");
    expect(await start(send)).toBe(made);
    expect(send).not.toHaveBeenCalled();
    expect(await start(send)).toBe("second");
  });

  it("goes again where nothing was made, the words differ or the server refused it", async () => {
    await loseStart();
    invoke.mockResolvedValueOnce(null);
    const again = vi.fn(async (_id: string) => "again");
    expect(await start(again)).toBe("again");
    expect(again, "under its first id, which its server starts once").toHaveBeenCalledWith(lost);
    await loseStart();
    expect(await start(async () => "other", "x")).toBe("other");
    await start(() => Promise.reject("no such branch")).catch(() => {});
    expect(unsureStart("issue", "w")).toBe(null);
  });

  it("waits for one whose row is there and whose prompt is not", async () => {
    vi.useFakeTimers();
    await loseStart();
    invoke.mockResolvedValue({ sessionId: lost, status: "idle", events: [] });
    const send = vi.fn(async () => "again");
    await expect(start(send)).rejects.toThrow("still starting");
    expect(send).not.toHaveBeenCalled();
    vi.advanceTimersByTime(61_000);
    expect(await start(send)).toBe("again");
  });

  it("is not asked after while its server is down", async () => {
    await loseStart();
    connected.clear();
    expect(unsureStart("issue", "w")).toBe(null);
  });
});
