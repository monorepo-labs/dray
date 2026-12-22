import { createHmac } from "node:crypto";

import { type Answer, type Call, SlackError } from "./api.ts";
import { type Machine, readPicks, resolve, said } from "./defaults.ts";
import { type Message, tell, usableAddress } from "./machine.ts";
import type { Policy } from "./policy.ts";
import type { Agent, Picks, Registered, Scope, Store, Thread, ThreadId, Workspace } from "./store.ts";
import { escape, namer, plain, type SlackMessage, wordsOf } from "./words.ts";

/// Between Slack and people's machines. A message is read, handed to the
/// machine it is for and forgotten: nothing here stores or logs one.

const THREAD_LIFE_MS = 90 * 24 * 60 * 60 * 1000;
/// The most of a thread handed on: its opening message and the newest.
const THREAD_CHARS = 100_000;
const PAGES = 5;

/// What Dray's own accounts say, read fresh on every message and press.
export interface Access {
  /// Machines somebody may use now, the one linked last first.
  machines(userId: string): Promise<{ id: string; name: string }[]>;
  /// Whether a machine is still linked, to anybody.
  linked(serverId: string): Promise<boolean>;
  name(userId: string): Promise<string>;
  /// Their role in an org, or null outside it.
  role(userId: string, orgId: string): Promise<string | null>;
}

export type Deps = {
  store: Store;
  access: Access;
  policy: Policy;
  slack: (token: string) => Call;
  seal: (plain: string, bound: string) => string;
  open: (sealed: string, bound: string) => string;
  /// Signs the ids of Dray's posts, so a machine can edit only its own.
  secret: string;
  origin: string;
  /// Lets a machine be at any address, for tests alone.
  anywhere?: boolean;
  now?: () => number;
};

/// Something somebody asked, wherever it came from.
type Note = ThreadId & { ts: string; user: string; text: string; files: number; via: "mention" | "reply" };

type Names = (user: string) => string;
type Read = {
  earlier: Message["earlier"];
  missing: "none" | "some" | "all";
  /// How far it got, null for nowhere, so the next mention goes on from there.
  to: string | null;
  /// The mention itself, where the read reached it.
  own: SlackMessage | null;
};

export type Posted = { status: number; body: Record<string, unknown> };

const SLACK_ID = /^[A-Z0-9]{1,32}$/;
const SLACK_TS = /^\d{1,12}\.\d{1,8}$/;

export class SlackApp {
  private readonly d: Deps;

  constructor(deps: Deps) {
    this.d = deps;
  }

  private now() {
    return (this.d.now ?? Date.now)();
  }

  private call(ws: Workspace): Call {
    return this.d.slack(this.d.open(ws.token, `slack:${ws.team}`));
  }

  /// An event Slack sent, its signature already checked.
  async event(body: Answer): Promise<void> {
    const event = body.event as Answer | undefined;
    const team = typeof body.team_id === "string" ? body.team_id : "";
    if (body.type !== "event_callback" || !event || !team) return;
    const removed = event.type === "app_uninstalled" || (event.type === "tokens_revoked" && event.tokens?.bot?.length);
    if (removed) return this.d.store.dropWorkspace(team);
    if (event.type !== "app_mention" || (event.subtype && !["thread_broadcast", "file_share"].includes(event.subtype))) return;
    const { channel, ts, user, bot_id } = event;
    if (!SLACK_ID.test(channel) || !SLACK_TS.test(ts) || !SLACK_ID.test(user) || bot_id) return;
    const ws = await this.d.store.workspace(team);
    if (!ws || user === ws.botUser) return;
    const thread = SLACK_TS.test(event.thread_ts) ? event.thread_ts : ts;
    await this.heard(ws, { team, channel, thread, ts, user, text: wordsOf(event), files: event.files?.length ?? 0, via: "mention" });
  }

  /// A button press or a sent form, its signature already checked.
  async interaction(p: Answer): Promise<void> {
    const ws = await this.d.store.workspace(p.team?.id ?? "");
    const user = p.user?.id;
    if (!ws || !SLACK_ID.test(user)) return;
    if (p.type === "view_submission" && p.view?.callback_id === "dray_reply") {
      const { channel, thread } = JSON.parse(p.view.private_metadata) as ThreadId;
      const text = String(p.view.state?.values?.words?.words?.value ?? "");
      if (text.trim()) await this.heard(ws, { team: ws.team, channel, thread, ts: `view-${p.view.id}`, user, text, files: 0, via: "reply" });
      return;
    }
    const action = p.type === "block_actions" ? p.actions?.[0] : null;
    const channel = p.channel?.id ?? p.container?.channel_id;
    const post = p.container?.message_ts ?? p.message?.ts;
    const thread = p.container?.thread_ts ?? p.message?.thread_ts ?? post;
    if (!action || !SLACK_ID.test(channel) || !SLACK_TS.test(thread) || !SLACK_TS.test(post)) return;
    const id = { team: ws.team, channel, thread };
    if (action.action_id === "dray_start" || action.action_id === "dray_cancel") {
      return this.held(ws, id, user, post, action.action_id === "dray_start");
    }
    const machine = await this.mayUse(ws, id, user);
    if (!machine) return;
    if (action.action_id === "dray_reply") {
      await this.call(ws)("views.open", { trigger_id: p.trigger_id, view: replyForm(id) });
      return;
    }
    const [step, at] = String(action.value ?? "").split(".").map(Number);
    if (!/^dray_\d+$/.test(action.action_id) || !Number.isInteger(step) || !Number.isInteger(at)) return;
    const press = { place: `${ws.team}/${channel}`, thread, card: this.handle(machine.registered.serverId, id, post), user, step, at };
    if (!(await tell(machine.registered, this.keyOf(machine.registered), "press", press))) {
      await this.whisper(ws, id, user, `${escape(machine.name)} isn't answering. Press again once it's back.`);
    }
  }

  /// The machine a thread is on, where `user` may use it. Tells them why not.
  private async mayUse(ws: Workspace, id: ThreadId, user: string): Promise<{ registered: Registered; name: string } | null> {
    const person = await this.d.store.person(ws.team, user);
    if (!person) {
      await this.askToConnect(ws, id, user);
      return null;
    }
    const thread = await this.d.store.thread(id);
    const machine = thread && (await this.d.access.machines(person.userId)).find((m) => m.id === thread.serverId);
    const registered = machine && (await this.d.store.machine(machine.id));
    if (registered) return { registered, name: machine.name };
    await this.whisper(ws, id, user, thread && !machine && (await this.d.access.linked(thread.serverId)) ? NO_ACCESS : GONE);
    return null;
  }

  /// `back` is the thread as a Start press already read it back, and what it
  /// called the people in it.
  private async heard(ws: Workspace, note: Note, back?: { read: Read; names: Names }): Promise<void> {
    const { store, access } = this.d;
    const person = await store.person(ws.team, note.user);
    if (!person) return this.askToConnect(ws, note, note.user);
    const mine = await access.machines(person.userId);
    const machines: Machine[] = [];
    const registered = new Map<string, Registered>();
    for (const { id, name } of mine) {
      const r = await store.machine(id);
      if (!r) continue;
      registered.set(id, r);
      machines.push({ id, name, bots: r.bots, projects: r.projects, agents: r.agents });
    }

    const row = await store.thread(note);
    const old = row && (await access.linked(row.serverId)) ? row : null;
    // Its machine took it, or is about to. One still waiting for a press can
    // be sent elsewhere by a new mention.
    const settled = old && (old.taken || !old.waiting) ? old : null;
    if (settled && !registered.has(settled.serverId)) {
      const name = mine.find((m) => m.id === settled.serverId)?.name;
      return this.whisper(ws, note, note.user, name ? `Slack is turned off on ${escape(name)}.` : NO_ACCESS);
    }
    if (!machines.length) return this.whisper(ws, note, note.user, mine.length ? NONE_ON : NO_MACHINE);

    const names = back?.names ?? (await this.names(ws, note.user, person.userId));
    let words = note.via === "reply" ? note.text.trim() : plain(note.text.replaceAll(`<@${ws.botUser}>`, " "), names);
    const layers = [
      await store.picks({ team: ws.team, userId: person.userId, channel: note.channel }),
      await store.picks({ team: ws.team, channel: note.channel }),
      await store.picks({ team: ws.team, userId: person.userId }),
      await store.picks({ team: ws.team }),
    ];
    if (!settled) {
      const opened = said(words, machines);
      layers.unshift(opened.picks);
      words = opened.words;
    }
    const found = resolve(layers, settled ? machines.filter((m) => m.id === settled.serverId) : machines);
    if (!found) return;
    const target = registered.get(found.machine.id)!;
    const key = this.keyOf(target);
    if (note.files) words += `${words ? "\n\n" : ""}[Files were attached in Slack. Dray can't pass them on yet.]`;

    const thread: Thread = {
      team: note.team,
      channel: note.channel,
      thread: note.thread,
      serverId: found.machine.id,
      taken: settled?.taken ?? false,
      readTo: old?.serverId === found.machine.id ? old.readTo : null,
      waiting: old?.waiting ?? null,
      usedAt: this.now(),
    };
    // Before the machine hears of it, since what it posts back is checked
    // against this row.
    await store.putThread(thread);

    const inThread = note.via === "mention" && note.thread !== note.ts;
    // The thread is read only for a machine that is there to take it.
    let read = back?.read ?? null;
    let took = !inThread || !!read || (await tell(target, key, "hello", {}));
    if (took) {
      read ??= inThread ? await this.readThread(ws, note, thread.readTo, names) : { earlier: [], missing: "none", to: note.ts, own: null };
      took = await tell(target, key, "message", {
        place: `${ws.team}/${note.channel}`,
        thread: note.thread,
        ts: note.ts,
        user: note.user,
        who: names(note.user),
        words,
        to: found.to,
        earlier: read.earlier,
        partial: read.missing !== "none",
      });
    }
    if (!took || !read) return this.away(ws, note, found.machine.name, thread);

    // Read again: the machine may have been slow, and the row moved meanwhile.
    const latest = (await store.thread(note)) ?? thread;
    // A form's words say nothing of the thread, nor of a mention waiting there.
    const mention = note.via === "mention";
    await store.putThread({ ...latest, taken: true, ...(mention && { readTo: read.to ?? latest.readTo, waiting: null }) });
    if (mention) {
      if (thread.waiting) await this.edit(ws, note, thread.waiting.post, `Sent to ${escape(found.machine.name)}.`);
      // One is there already on a message Slack told twice.
      await this.call(ws)("reactions.add", { channel: note.channel, timestamp: note.ts, name: "eyes" }).catch(quiet("reaction"));
    }
    if (read.missing !== "none") {
      const all = read.missing === "all";
      await this.whisper(ws, note, note.user, all ? THREAD_UNREAD : THREAD_PARTLY_READ);
    }
  }

  private async names(ws: Workspace, user: string, userId: string | undefined): Promise<Names> {
    const asked = userId ? oneLine(await this.d.access.name(userId)) : "";
    return namer({ [ws.botUser]: "Dray", [user]: asked || "Someone" });
  }

  /// Everything said in a thread before a mention, since its machine last
  /// heard. Read at that moment and never otherwise. An app outside Slack's
  /// Marketplace gets 15 messages a minute per workspace, so part of it, or
  /// none, is ordinary, and a task short of context beats no task.
  private async readThread(ws: Workspace, note: Note, since: string | null, names: Names): Promise<Read> {
    const call = this.call(ws);
    const found: SlackMessage[] = [];
    let cursor: string | undefined;
    let missing: Read["missing"] = "none";
    for (let page = 0; ; page++) {
      if (page === PAGES) {
        missing = "some";
        break;
      }
      try {
        const said = await call("conversations.replies", {
          channel: note.channel,
          ts: note.thread,
          oldest: since ?? undefined,
          latest: note.ts,
          inclusive: true,
          limit: 1000,
          cursor,
        });
        found.push(...((said.messages ?? []) as SlackMessage[]));
        cursor = said.response_metadata?.next_cursor || undefined;
      } catch (e) {
        quiet("thread")(e);
        missing = found.length ? "some" : "all";
        break;
      }
      if (!cursor) break;
    }
    const own = found.find((m) => m.ts === note.ts) ?? null;
    // Pages come oldest first, so what is missing is after the last one read.
    const last = found.reduce<string | null>((max, m) => (m.ts && (!max || m.ts > max) ? m.ts : max), null);
    const to = missing === "none" ? note.ts : last;
    const before = found.filter(
      (m) => m.ts && m.ts < note.ts && (!since || m.ts > since) && m.user !== ws.botUser && (!m.subtype || SPOKEN.has(m.subtype)),
    );
    const earlier: Read["earlier"] = [];
    for (const m of before.sort((a, b) => (a.ts! < b.ts! ? -1 : 1))) {
      const words = plain(wordsOf(m), names);
      if (words) earlier.push({ who: m.user ? names(m.user) : oneLine(m.username ?? "") || "An app", words });
    }
    let room = THREAD_CHARS - (earlier[0]?.words.length ?? 0);
    let from = earlier.length;
    while (from > 1 && (room -= earlier[from - 1].words.length) >= 0) from--;
    if (from > 1) {
      earlier.splice(1, from - 1);
      missing = "some";
    }
    // The opening message alone may be longer than all there is room for.
    if (earlier[0]) earlier[0].words = earlier[0].words.slice(0, THREAD_CHARS);
    return { earlier, missing, to, own };
  }

  /// Its machine is not there. A mention stays in Slack for a press on Start.
  private async away(ws: Workspace, note: Note, name: string, thread: Thread) {
    if (note.via === "reply") {
      return this.whisper(ws, note, note.user, `${escape(name)} isn't answering, so this wasn't sent:\n>${escape(note.text).replaceAll("\n", "\n>")}`);
    }
    if (thread.waiting) await this.edit(ws, note, thread.waiting.post, "Replaced by the one below.");
    const post = await this.call(ws)("chat.postMessage", {
      channel: note.channel,
      thread_ts: note.thread,
      ...waitingCard(`${escape(name)} isn't answering.`, note.ts),
    });
    // Only now is there anything to wait for: a card that failed to post
    // must not leave a thread nobody can start.
    await this.d.store.putThread({ ...thread, waiting: { ts: note.ts, user: note.user, post: String(post.ts), back: false } });
  }

  /// Start or Cancel, on a mention whose machine was asleep.
  private async held(ws: Workspace, id: ThreadId, user: string, post: string, start: boolean) {
    const thread = await this.d.store.thread(id);
    const waiting = thread?.waiting;
    if (!thread || waiting?.post !== post) return this.whisper(ws, id, user, "That one has closed.");
    if (waiting.user !== user) return this.whisper(ws, id, user, `Only <@${waiting.user}> can press this.`);
    if (start) return this.startHeld(ws, thread, true);
    if (thread.taken) await this.d.store.putThread({ ...thread, waiting: null });
    else await this.d.store.dropThread(id);
    await this.edit(ws, id, post, "Cancelled.");
  }

  /// Sends a mention whose machine was asleep, its words read back from Slack.
  private async startHeld(ws: Workspace, thread: Thread, pressed: boolean) {
    const { ts, user } = thread.waiting!;
    const say = (words: string) => (pressed ? this.whisper(ws, thread, user, words) : Promise.resolve());
    const registered = await this.d.store.machine(thread.serverId);
    if (!registered || !(await this.d.access.linked(thread.serverId))) return say(GONE);
    if (!(await tell(registered, this.keyOf(registered), "hello", {}))) return say("It still isn't answering.");
    const note: Note = { team: thread.team, channel: thread.channel, thread: thread.thread, ts, user, text: "", files: 0, via: "mention" };
    const person = await this.d.store.person(ws.team, user);
    const names = await this.names(ws, user, person?.userId);
    const read = await this.readThread(ws, note, thread.readTo, names);
    let own = read.own;
    if (!own && read.missing !== "all") {
      // Past what one read reaches.
      const only = { channel: note.channel, ts: note.thread, oldest: ts, latest: ts, inclusive: true, limit: 15 };
      const said = await this.call(ws)("conversations.replies", only).catch(quiet("thread"));
      own = ((said?.messages ?? []) as SlackMessage[]).find((m) => m.ts === ts) ?? null;
    }
    if (!own) return say("I can't read your message back from Slack right now. Mention me again.");
    note.text = wordsOf(own);
    note.files = own.files?.length ?? 0;
    await this.heard(ws, note, { read, names });
  }

  /// A machine says where it is and what it has, on starting, on waking and
  /// whenever that changes.
  async register(serverId: string, given: Answer): Promise<boolean> {
    const address = String(given.address ?? "");
    const key = String(given.key ?? "");
    if (!usableAddress(address, this.d.anywhere) || key.length < 32 || key.length > 200) return false;
    const { store } = this.d;
    await store.putMachine({
      serverId,
      address,
      key: this.d.seal(key, `slack-machine:${serverId}`),
      bots: list(given.bots, 200).map((b) => ({ id: text(b.id), name: text(b.name) })),
      projects: list(given.projects, 500).map(text).filter(Boolean),
      agents: list(given.agents, 50).map(
        (a): Agent => ({ id: text(a.id), label: text(a.label), models: list(a.models, 60).map((m) => ({ id: text(m.id), label: text(m.label) })) }),
      ),
    });
    await store.dropThreadsBefore(this.now() - THREAD_LIFE_MS);
    for (const thread of await store.waiting(serverId)) {
      const ws = await store.workspace(thread.team);
      if (!ws || !thread.waiting) continue;
      try {
        if (this.d.policy.startsByItself) {
          await this.startHeld(ws, thread, false);
        } else if (!thread.waiting.back) {
          const name = (await this.machineName(thread.waiting.user, thread)) ?? "Its machine";
          const card = waitingCard(`${escape(name)} is back.`, thread.waiting.ts);
          await this.call(ws)("chat.update", { channel: thread.channel, ts: thread.waiting.post, ...card });
          await store.putThread({ ...thread, waiting: { ...thread.waiting, back: true } });
        }
      } catch (e) {
        quiet("back")(e);
      }
    }
    return true;
  }

  private async machineName(user: string, thread: Thread) {
    const person = await this.d.store.person(thread.team, user);
    return person && (await this.d.access.machines(person.userId)).find((m) => m.id === thread.serverId)?.name;
  }

  /// Slack is turned off on a machine, or it is unlinked.
  async forget(serverId: string) {
    await this.d.store.dropMachine(serverId);
  }

  /// A machine says something in a thread of its own. It never holds Slack's
  /// token, which could post anywhere in the workspace, and the buttons are
  /// drawn here, so it can't pass off anything else as Dray's.
  async post(serverId: string, given: Answer): Promise<Posted> {
    const [team, channel] = String(given.place ?? "").split("/");
    const id = { team, channel: channel ?? "", thread: String(given.thread ?? "") };
    const thread = await this.d.store.thread(id);
    const ws = thread?.serverId === serverId ? await this.d.store.workspace(team) : null;
    if (!thread || !ws) return { status: 404, body: { error: "not_your_thread" } };
    const call = this.call(ws);
    const said = typeof given.text === "string" ? given.text : "";
    const to = { channel: id.channel, thread_ts: id.thread, unfurl_links: false, unfurl_media: false };
    const as = text(given.as) ? { username: text(given.as) } : {};
    try {
      if (typeof given.edit === "string") {
        const ts = given.edit.split("~")[0];
        if (given.edit !== this.handle(serverId, id, ts)) return { status: 404, body: { error: "not_your_post" } };
        await call("chat.update", { channel: id.channel, ts, ...section(said) });
        return { status: 200, body: {} };
      }
      if (typeof given.only === "string") {
        await call("chat.postEphemeral", { channel: id.channel, thread_ts: id.thread, user: given.only, text: said });
        return { status: 200, body: {} };
      }
      const body = Array.isArray(given.buttons) ? card(said, given.buttons.map(text), Number(given.step) || 0, given.own === true) : { markdown_text: said };
      const posted = await call("chat.postMessage", { ...to, ...as, ...body });
      await this.touch(id);
      return { status: 200, body: { id: this.handle(serverId, id, String(posted.ts)) } };
    } catch (e) {
      if (!(e instanceof SlackError)) throw e;
      if (e.wait !== null) return { status: 429, body: { wait: e.wait } };
      return { status: e.code === "unreachable" ? 503 : 422, body: { error: e.code } };
    }
  }

  private async touch(id: ThreadId) {
    const row = await this.d.store.thread(id);
    if (row && this.now() - row.usedAt > 60 * 60 * 1000) await this.d.store.putThread({ ...row, usedAt: this.now() });
  }

  /// A post's id as its machine holds it, good for that machine and thread alone.
  private handle(serverId: string, id: ThreadId, ts: string): string {
    const whole = JSON.stringify([serverId, id.team, id.channel, id.thread, ts]);
    return `${ts}~${createHmac("sha256", this.d.secret).update(whole).digest("base64url")}`;
  }

  private keyOf(machine: Registered): string {
    return this.d.open(machine.key, `slack-machine:${machine.serverId}`);
  }

  /// Everything a settings screen needs of one channel's defaults, or null
  /// for somebody not connected there.
  async defaults(userId: string, team: string, channel?: string) {
    const { store, access, policy } = this.d;
    const ws = await store.workspace(team);
    if (!ws) return null;
    const role = await access.role(userId, ws.orgId);
    const maySetShared = !!role && policy.setsDefaults(role);
    if (!maySetShared && !(await store.personOf(team, userId))) return null;
    const machines = [];
    for (const m of await access.machines(userId)) {
      const r = await store.machine(m.id);
      if (r) machines.push({ ...m, bots: r.bots, projects: r.projects, agents: r.agents });
    }
    return {
      maySetShared,
      machines,
      mine: await store.picks({ team, userId }),
      workspace: await store.picks({ team }),
      ...(channel && { mineHere: await store.picks({ team, userId, channel }), channel: await store.picks({ team, channel }) }),
    };
  }

  /// Sets one default whole. `shared` is the channel's or the workspace's.
  async setDefaults(userId: string, team: string, channel: string | undefined, shared: boolean, given: unknown) {
    const { store, access, policy } = this.d;
    const ws = await store.workspace(team);
    if (!ws) return 404;
    if (shared) {
      const role = await access.role(userId, ws.orgId);
      if (!role || !policy.setsDefaults(role)) return 403;
    } else if (!(await store.personOf(team, userId))) return 403;
    const picks: Picks | null = readPicks(given);
    if (!picks || (channel !== undefined && !SLACK_ID.test(channel))) return 400;
    const scope: Scope = { team, ...(channel && { channel }), ...(!shared && { userId }) };
    await store.putPicks(scope, picks);
    return 200;
  }

  /// To one person alone. A failure is only a line they miss.
  private async whisper(ws: Workspace, id: ThreadId, user: string, words: string, blocks?: unknown[]) {
    await this.call(ws)("chat.postEphemeral", { channel: id.channel, thread_ts: id.thread, user, text: words, blocks }).catch(quiet("whisper"));
  }

  private async edit(ws: Workspace, id: ThreadId, ts: string, words: string) {
    await this.call(ws)("chat.update", { channel: id.channel, ts, ...section(words) }).catch(quiet("edit"));
  }

  private async askToConnect(ws: Workspace, id: ThreadId, user: string) {
    const words = "Connect your Dray account to start tasks from Slack. Then mention me again.";
    const url = `${this.d.origin}/api/slack/connect?team=${ws.team}`;
    const button = { type: "button", action_id: "dray_connect", url, style: "primary", text: { type: "plain_text", text: "Connect" } };
    await this.whisper(ws, id, user, words, [...section(words).blocks, { type: "actions", elements: [button] }]);
  }
}

const SPOKEN = new Set(["thread_broadcast", "file_share", "bot_message"]);
const NO_ACCESS = "This thread runs on a machine you don't have access to. Mention me in a new thread to use your own.";
const GONE = "The machine this ran on is gone. Mention me again to start on another.";
const NO_MACHINE = "You have no machine linked to Dray. Link one in the Dray app, then mention me again.";
const NONE_ON = "Slack isn't turned on for any of your machines. Turn it on in Dray, then mention me again.";
const THREAD_UNREAD = "Slack wouldn't let me read this thread just now, so I'm going by your message alone. Mention me again in a minute if the rest matters.";
const THREAD_PARTLY_READ = "Slack let me read only part of this thread. Paste anything I should know that I seem to miss.";

const text = (v: unknown) => (typeof v === "string" ? v.slice(0, 200) : "");
const list = (v: unknown, most: number): any[] => (Array.isArray(v) ? v.slice(0, most).filter((e) => e !== null && e !== undefined) : []);

/// A name somebody chose, which an agent will read.
function oneLine(name: string): string {
  return name.replace(/[\u0000-\u001f\u007f[\]]/g, "").trim().slice(0, 60);
}

/// Logs a failure by its code and nothing else.
export function quiet(what: string) {
  return (e: unknown): null => {
    console.error(`slack ${what}: ${e instanceof SlackError ? e.code : "failed"}`);
    return null;
  };
}

function section(words: string) {
  return { text: words, blocks: [{ type: "section", text: { type: "mrkdwn", text: words.slice(0, 2900) || " " } }] as object[] };
}

const button = (action_id: string, label: string, value: string) => ({
  type: "button",
  action_id,
  value,
  text: { type: "plain_text", text: label.slice(0, 74) },
});

/// A card's button carries its step and place alone; what it means stays on
/// the machine.
function card(words: string, labels: string[], step: number, own: boolean) {
  const elements = labels.slice(0, 24).map((label, at) => button(`dray_${at}`, label || "…", `${step}.${at}`));
  if (own) elements.push(button("dray_reply", "Reply", "reply"));
  const { text, blocks } = section(words);
  return { text, blocks: elements.length ? [...blocks, { type: "actions", elements }] : blocks };
}

function waitingCard(words: string, ts: string) {
  const { text, blocks } = section(words);
  return { text, blocks: [...blocks, { type: "actions", elements: [button("dray_start", "Start", ts), button("dray_cancel", "Cancel", ts)] }] };
}

function replyForm(id: ThreadId) {
  return {
    type: "modal",
    callback_id: "dray_reply",
    private_metadata: JSON.stringify({ channel: id.channel, thread: id.thread }),
    title: { type: "plain_text", text: "Reply to Dray" },
    submit: { type: "plain_text", text: "Send" },
    blocks: [
      {
        type: "input",
        block_id: "words",
        label: { type: "plain_text", text: "Your reply" },
        element: { type: "plain_text_input", action_id: "words", multiline: true },
      },
    ],
  };
}
