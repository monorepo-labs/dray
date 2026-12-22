import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { after, beforeEach, describe, test } from "node:test";

import { slackApi } from "../src/lib/slack/api.ts";
import { SlackApp } from "../src/lib/slack/app.ts";
import { finishConnect, finishInstall, SCOPES, startConnect, startInstall } from "../src/lib/slack/connect.ts";
import { readPicks, resolve, said } from "../src/lib/slack/defaults.ts";
import { slackEvents, slackInteractions } from "../src/lib/slack/http.ts";
import { usableAddress } from "../src/lib/slack/machine.ts";
import { POLICY } from "../src/lib/slack/policy.ts";
import { MemoryStore } from "../src/lib/slack/store.ts";
import { namer, plain } from "../src/lib/slack/words.ts";
import { open, seal } from "../src/lib/cloud/vault.ts";
import { errorCode, thrownKind } from "../src/lib/errorReport.ts";
import { BOT_USER, CLIENT_ID, CLIENT_SECRET, fakeSlack, SIGNING_SECRET } from "./fake-slack.mjs";

/// The site's half of Slack, whole: a fake Slack posting signed events over
/// HTTP, the real routes' code with a store in memory, and a fake machine.

process.env.DRAY_VAULT_KEY = randomBytes(32).toString("base64");

const ANA = "UANA";
const BOB = "UBOB";
const running = [];
after(() => Promise.all(running.map((r) => r.stop())));

/// Everything logged, whatever wrote it. What a test prints goes round it.
const logged = [];
for (const level of ["log", "info", "warn", "error"]) console[level] = (...args) => logged.push(args.map(String).join(" "));

async function serve(handle) {
  const server = createServer(async (req, res) => {
    let raw = "";
    for await (const chunk of req) raw += chunk;
    await handle(req, raw, res);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const stop = () => {
    server.closeAllConnections();
    return new Promise((r) => server.close(r));
  };
  const it = { url: `http://127.0.0.1:${server.address().port}`, stop };
  running.push(it);
  return it;
}

/// A machine, as the site meets one: awake or not, taking what it is told.
async function fakeMachine(name) {
  const m = { name, key: randomBytes(24).toString("hex"), awake: true, slow: 0, heard: [], pressed: [], hellos: 0 };
  const it = await serve(async (req, raw, res) => {
    if (!m.awake) return res.destroy();
    if (req.headers.authorization !== `Bearer ${m.key}`) return res.writeHead(401).end();
    if (m.slow) await new Promise((r) => setTimeout(r, m.slow));
    const body = JSON.parse(raw);
    if (req.url === "/hello") m.hellos++;
    if (req.url === "/message") m.heard.push(body);
    if (req.url === "/press") m.pressed.push(body);
    res.writeHead(200).end("{}");
  });
  m.url = it.url;
  return m;
}

const AGENTS = [
  { id: "claude_code", label: "Claude Code", models: [{ id: "opus", label: "Opus 5.6" }, { id: "sonnet", label: "Sonnet 5.6" }] },
  { id: "codex", label: "Codex", models: [{ id: "gpt-6-sol", label: "GPT-6 Sol" }] },
];

let slack, store, people, machines, app, door, laptop, policy, routeError;

/// The access rule's tables, in small: user → machines, newest link first.
const access = {
  machines: async (userId) => (people[userId]?.machines ?? []).filter((id) => machines[id]).map((id) => ({ id, name: machines[id].name })),
  linked: async (id) => !!machines[id],
  name: async (userId) => people[userId]?.name ?? "",
  role: async (userId, org) => people[userId]?.roles?.[org] ?? null,
};

const register = (id, over = {}) =>
  app.register(id, { address: machines[id].url, key: machines[id].key, bots: [], projects: ["web"], agents: AGENTS, ...over });

beforeEach(async () => {
  logged.length = 0;
  routeError = [];
  slack = await fakeSlack();
  running.push(slack);
  store = new MemoryStore();
  policy = { ...POLICY };
  laptop = await fakeMachine("Ana's MacBook");
  machines = { m1: laptop };
  people = {
    ana: { name: "Ana Silva", machines: ["m1"], roles: { org: "owner" } },
    bob: { name: "Bob", machines: [], roles: { org: "member" } },
  };
  const site = await serve(async (req, raw, res) => {
    const request = new Request(`http://site${req.url}`, { method: "POST", headers: req.headers, body: raw });
    const route = req.url === "/api/slack/events" ? slackEvents : slackInteractions;
    try {
      const said = await route(request, door, (work) => void work());
      res.writeHead(said.status).end(await said.text());
    } catch (e) {
      routeError.push({ thrown: thrownKind(e), code: errorCode(e) });
      res.writeHead(500).end();
    }
  });
  slack.app = site.url;
  app = new SlackApp({
    store,
    access,
    policy,
    slack: (token) => slackApi(slack.base, token),
    seal,
    open,
    secret: "s",
    origin: "https://drayhq.test",
    anywhere: true,
  });
  door = { app, signingSecret: SIGNING_SECRET };
  await store.putWorkspace({ team: "T1", name: "Acme", orgId: "org", addedBy: "ana", botUser: BOT_USER, token: seal(slack.token(), "slack:T1") });
  await store.putPerson({ team: "T1", user: ANA, userId: "ana" });
  await register("m1");
});

const mention = (words, over) => slack.say("C1", ANA, `<@${BOT_USER}> ${words}`, over);
const heard = (n = 1, m = laptop) => slack.wait(`message ${n}`, () => m.heard.length >= n && m.heard[n - 1]);
const whispered = (user, words) => slack.wait(words, () => slack.posts.find((p) => p.onlyFor === user && p.text.includes(words)));
const buttons = (post) => slack.buttons(post).map((b) => b.text.text);
const quiet = () => new Promise((r) => setTimeout(r, 150));
const reads = () => slack.calls.filter((c) => c.method === "conversations.replies");
const row = (thread) => store.thread({ team: "T1", channel: "C1", thread });

describe("a mention", () => {
  test("goes to the person's machine, and what the machine says comes back", async () => {
    const ts = mention("fix the &lt;login&gt;");
    const got = await heard();
    assert.deepEqual(got, {
      place: "T1/C1", thread: ts, ts, user: ANA, who: "Ana Silva", words: "fix the <login>", to: {}, earlier: [], partial: false,
    });
    await slack.wait("a reaction", () => slack.reactions.find((r) => r.ts === ts && r.name === "eyes"));
    assert.equal(reads().length, 0, "a message with no thread over it reads nothing");

    const said = await app.post("m1", { place: "T1/C1", thread: ts, text: "Started in **web**." });
    assert.equal(said.status, 200);
    assert.equal((await slack.waitFor(ts, "Started in **web**.")).thread, ts);
    const card = await app.post("m1", { place: "T1/C1", thread: ts, text: "Wants to use *Bash*", buttons: ["Allow once", "Deny"], step: 0, as: "Ops" });
    const post = await slack.waitFor(ts, "Wants to use");
    assert.deepEqual([buttons(post), post.as], [["Allow once", "Deny"], "Ops"]);
    await slack.press(post.ts, "Deny", ANA);
    assert.deepEqual(laptop.pressed, [{ place: "T1/C1", thread: ts, card: card.body.id, user: ANA, step: 0, at: 1 }]);
    await app.post("m1", { place: "T1/C1", thread: ts, edit: card.body.id, text: "*Deny*, <@UANA>" });
    assert.deepEqual([post.text, buttons(post)], ["*Deny*, <@UANA>", []]);
  });

  test("a body Slack did not sign, or signed long ago, is refused", async () => {
    const real = await fetch(`${slack.app}/api/slack/events`, { method: "POST", body: "{}" });
    assert.equal(real.status, 401);
    const { sign } = await import("../src/lib/slack/signature.ts");
    const old = String(Math.floor(Date.now() / 1000) - 600);
    for (const [timestamp, signature] of [[old, sign(SIGNING_SECRET, old, "{}")], ["x", "v0=1"], [String(Math.floor(Date.now() / 1000)), sign("other", old, "{}")]]) {
      const headers = { "x-slack-request-timestamp": timestamp, "x-slack-signature": signature };
      assert.equal((await fetch(`${slack.app}/api/slack/events`, { method: "POST", headers, body: "{}" })).status, 401);
    }
  });

  test("Slack's first question of the address is answered", async () => {
    const { sign } = await import("../src/lib/slack/signature.ts");
    const body = JSON.stringify({ type: "url_verification", challenge: "abc" });
    const now = String(Math.floor(Date.now() / 1000));
    const headers = { "x-slack-request-timestamp": now, "x-slack-signature": sign(SIGNING_SECRET, now, body) };
    const said = await fetch(`${slack.app}/api/slack/events`, { method: "POST", headers, body });
    assert.deepEqual(await said.json(), { challenge: "abc" });
  });

  test("Dray's own words, an edit and an unknown workspace start nothing", async () => {
    await slack.event({ type: "app_mention", user: BOT_USER, text: "x", ts: "1.1", channel: "C1" });
    await slack.event({ type: "app_mention", user: ANA, bot_id: "B1", text: "x", ts: "1.2", channel: "C1" });
    await slack.event({ type: "app_mention", subtype: "message_changed", user: ANA, text: "x", ts: "1.3", channel: "C1" });
    await slack.event({ type: "app_mention", user: ANA, text: "x", ts: "1.4", channel: "C1" }, { team_id: "T9" });
    assert.deepEqual([laptop.heard, slack.posts], [[], []]);
    assert.ok(slack.deliveries.every((d) => d.status === 200));
  });

  test("a slow machine has Slack answered first, and once", async () => {
    door.answerWithin = 50;
    laptop.slow = 200;
    const ts = mention("take your time");
    await slack.told;
    assert.equal(laptop.heard.length, 0);
    await heard();
    await slack.wait("a reaction", () => slack.reactions.find((r) => r.ts === ts));
    assert.equal(slack.deliveries.length, 1);
  });

  test("a failure on our side has Slack send it again", async () => {
    let failed = false;
    const real = store.person.bind(store);
    store.person = async (...a) => {
      if (failed) return real(...a);
      failed = true;
      throw new Error("the database is away");
    };
    mention("fix it");
    await heard();
    assert.deepEqual(slack.deliveries.map((d) => d.status), [503, 200]);
  });

  test("taking Dray out of a workspace takes everything of its along", async () => {
    mention("fix it");
    await heard();
    await store.putPicks({ team: "T1" }, { to: "task" });
    await slack.event({ type: "app_uninstalled" });
    assert.equal(await store.workspace("T1"), null);
    assert.equal(await store.person("T1", ANA), null);
    assert.deepEqual(await store.picks({ team: "T1" }), {});
    assert.equal(await row(laptop.heard[0].thread), null);
  });
});

describe("reading a thread", () => {
  test("a mention far down takes everything said above it along, once", async () => {
    const thread = slack.say("C1", BOB, "login is broken");
    slack.say("C1", "UCY", "<@UBOB> same here", { thread });
    slack.posts.push({ channel: "C1", ts: slack.posts.at(-1).ts.replace(/\d{6}$/, "000900"), thread, bot_id: "B7", username: "Sentry", text: "", attachments: [{ title: "TypeError", text: "at login.ts" }] });
    slack.posts.push({ channel: "C1", ts: slack.posts.at(-1).ts.replace(/\d{6}$/, "000901"), thread, user: "UCY", subtype: "channel_join", text: "joined" });
    const first = slack.posts.at(-1).ts.replace(/\d{6}$/, "000902");
    slack.posts.push({ channel: "C1", ts: first, thread, user: ANA, text: `<@${BOT_USER}> fix it` });
    slack.event({ type: "app_mention", user: ANA, text: `<@${BOT_USER}> fix it`, ts: first, channel: "C1", thread_ts: thread });
    const got = await heard();
    assert.deepEqual(got.earlier, [
      { who: "Person A", words: "login is broken" },
      { who: "Person B", words: "@Person A same here" },
      { who: "Sentry", words: "TypeError\nat login.ts" },
    ]);
    assert.deepEqual([got.words, got.partial], ["fix it", false]);
    await slack.wait("a reaction", () => slack.reactions.find((r) => r.ts === first));

    // Talk between two mentions reaches it with the second, and only that talk.
    await app.post("m1", { place: "T1/C1", thread, text: "Started." });
    const after = (n) => first.replace(/\d{6}$/, n);
    slack.posts.push({ channel: "C1", ts: after("000950"), thread, user: BOB, text: "only on Safari" });
    slack.posts.push({ channel: "C1", ts: after("000951"), thread, user: ANA, text: `<@${BOT_USER}> see above` });
    slack.event({ type: "app_mention", user: ANA, text: `<@${BOT_USER}> see above`, ts: after("000951"), channel: "C1", thread_ts: thread });
    const again = await heard(2);
    assert.deepEqual(again.earlier.map((e) => e.words), ["only on Safari"]);
  });

  test("a long thread is read page by page", async () => {
    slack.page = 10;
    const thread = slack.say("C1", BOB, "one");
    for (let i = 2; i <= 25; i++) slack.say("C1", BOB, `message ${i}`, { thread });
    mention("sum it up", { thread });
    assert.equal((await heard()).earlier.length, 25);
    assert.equal(reads().length, 3);
  });

  test("outside the Marketplace it goes on with the 15 it gets, then with none, and says so", async () => {
    slack.unlisted = true;
    const thread = slack.say("C1", BOB, "one");
    for (let i = 2; i <= 20; i++) slack.say("C1", BOB, `message ${i}`, { thread });
    mention("sum it up", { thread });
    const got = await heard();
    assert.deepEqual([got.earlier.length, got.partial], [15, true]);
    await whispered(ANA, "only part of this thread");
    // A minute on, the next mention goes on from there.
    await slack.wait("the row", async () => (await row(thread)).taken);
    slack.forgetReads();
    mention("and the rest?", { thread });
    assert.deepEqual((await heard(2)).earlier.map((e) => e.words), ["message 16", "message 17", "message 18", "message 19", "message 20", "@Dray sum it up"]);

    const other = slack.say("C1", BOB, "another");
    mention("and this", { thread: other });
    const none = await heard(3);
    assert.deepEqual([none.earlier, none.partial, none.words], [[], true, "and this"]);
    await whispered(ANA, "Mention me again in a minute");
    await slack.wait("the row", async () => (await row(other)).taken);
    assert.equal((await row(other)).readTo, null, "so the next mention reads it");
  });

  test("the opening message and the newest are kept of one too long to pass on", async () => {
    const thread = slack.say("C1", BOB, "the opening");
    for (let i = 0; i < 12; i++) slack.say("C1", BOB, `${i} `.padEnd(10_000, "x"), { thread });
    mention("fix it", { thread });
    const got = await heard();
    assert.equal(got.earlier[0].words, "the opening");
    assert.match(got.earlier.at(-1).words, /^11 /);
    assert.ok(got.partial && got.earlier.length < 12);
  });

  test("nothing is read for a stranger, or for a machine that isn't there", async () => {
    const thread = slack.say("C1", BOB, "private talk");
    slack.say("C1", BOB, `<@${BOT_USER}> hi`, { thread });
    await whispered(BOB, "Connect your Dray account");
    laptop.awake = false;
    mention("fix it", { thread });
    await slack.waitFor(thread, "isn't answering");
    assert.equal(reads().length, 0);
  });
});

describe("who may", () => {
  test("someone not connected is asked to, and only they see it", async () => {
    const ts = slack.say("C1", BOB, `<@${BOT_USER}> rm -rf`);
    const post = await whispered(BOB, "Connect your Dray account");
    assert.deepEqual([post.thread, slack.buttons(post)[0].url], [ts, "https://drayhq.test/api/slack/connect?team=T1"]);
    assert.equal(laptop.heard.length, 0);
  });

  test("a thread on somebody else's machine takes nothing from them", async () => {
    await store.putPerson({ team: "T1", user: BOB, userId: "bob" });
    machines.m2 = await fakeMachine("Bob's box");
    people.bob.machines = ["m2"];
    await register("m2");
    const thread = mention("fix it");
    await heard();
    await app.post("m1", { place: "T1/C1", thread, text: "Wants to use *Bash*", buttons: ["Allow once"], step: 0 });
    const card = await slack.waitFor(thread, "Wants to use");
    slack.say("C1", BOB, `<@${BOT_USER}> stop`, { thread });
    await whispered(BOB, "you don't have access to");
    await slack.press(card.ts, "Allow once", BOB);
    await quiet();
    assert.equal(slack.posts.filter((p) => p.onlyFor === BOB).length, 2);
    assert.deepEqual([laptop.heard.length, laptop.pressed.length, machines.m2.heard.length], [1, 0, 0]);
    assert.ok(!slack.posts.some((p) => p.onlyFor === BOB && p.text.includes("MacBook")), "nor is it named");

    // Given access to it, they are in.
    people.bob.machines = ["m2", "m1"];
    await slack.press(card.ts, "Allow once", BOB);
    assert.equal(laptop.pressed.length, 1);
    // And taken away, out at the next press.
    people.bob.machines = ["m2"];
    await slack.press(card.ts, "Allow once", BOB);
    assert.equal(laptop.pressed.length, 1);
  });

  test("no machine, none turned on, and one since unlinked are each said", async () => {
    const thread = mention("fix it");
    await heard();
    await app.forget("m1");
    mention("more", { thread });
    await whispered(ANA, "Slack is turned off on Ana's MacBook");
    mention("another");
    await whispered(ANA, "Slack isn't turned on for any of your machines");
    machines = {};
    mention("a third");
    await whispered(ANA, "You have no machine linked");
  });

  test("a thread whose machine is unlinked starts over on another", async () => {
    const thread = mention("fix it");
    await heard();
    const box = await fakeMachine("box");
    machines = { m2: box };
    people.ana.machines = ["m2"];
    await register("m2");
    await slack.wait("the row", async () => (await row(thread))?.taken);
    mention("again", { thread });
    await heard(1, box);
    assert.equal((await row(thread)).serverId, "m2");
  });

  test("a machine speaks in its own threads, about its own posts, alone", async () => {
    const thread = mention("fix it");
    await heard();
    const mine = await app.post("m1", { place: "T1/C1", thread, text: "Hi." });
    const theirs = mention("another");
    await heard(2);
    const status = async (server, body) => (await app.post(server, { place: "T1/C1", thread, text: "x", ...body })).status;
    assert.equal(await status("m2", {}), 404);
    assert.equal(await status("m1", { thread: "1.1" }), 404);
    assert.equal(await status("m1", { place: "T2/C1" }), 404);
    assert.equal(await status("m1", { edit: thread }), 404);
    assert.equal(await status("m1", { thread: theirs, edit: mine.body.id }), 404);
    assert.equal(await status("m1", { edit: mine.body.id }), 200);
  });

  test("Slack's own refusals and limits reach the machine as they are", async () => {
    const thread = mention("fix it");
    await heard();
    slack.limited["chat.postMessage"] = 1;
    const post = { place: "T1/C1", thread, text: "Hi." };
    assert.deepEqual(await app.post("m1", post), { status: 429, body: { wait: 1 } });
    slack.broken["chat.postMessage"] = "channel_not_found";
    assert.deepEqual(await app.post("m1", post), { status: 422, body: { error: "channel_not_found" } });
  });

  test("a machine can only be at our relay", () => {
    assert.ok(usableAddress("https://ab-12.relay.drayhq.com"));
    for (const bad of ["http://ab.relay.drayhq.com", "https://relay.drayhq.com.evil.io", "https://ab.relay.drayhq.com:8080", "https://ab.relay.drayhq.com/x", "https://a.b.relay.drayhq.com", "https://169.254.169.254", "https://u:p@ab.relay.drayhq.com", "nope"]) {
      assert.ok(!usableAddress(bad), bad);
    }
  });
});

describe("a machine that isn't answering", () => {
  const asleep = async (words, over) => {
    laptop.awake = false;
    const ts = mention(words, over);
    const card = await slack.waitFor(over?.thread ?? ts, "Ana's MacBook isn't answering.");
    await slack.wait("the row", async () => (await row(over?.thread ?? ts))?.waiting);
    return { ts, card };
  };

  test("waits for a press on Start, its words left in Slack", async () => {
    const { ts, card } = await asleep("web: fix the login");
    assert.deepEqual(buttons(card), ["Start", "Cancel"]);
    assert.ok(!JSON.stringify([await row(ts), card.blocks]).includes("login"));
    await slack.press(card.ts, "Start", ANA);
    await whispered(ANA, "still isn't answering");
    await store.putPerson({ team: "T1", user: BOB, userId: "bob" });
    await slack.press(card.ts, "Start", BOB);
    await whispered(BOB, "Only <@UANA> can press this");

    laptop.awake = true;
    await register("m1");
    assert.deepEqual([card.text, buttons(card)], ["Ana's MacBook is back.", ["Start", "Cancel"]]);
    await quiet();
    assert.equal(laptop.heard.length, 0, "and does not start by itself");
    await slack.press(card.ts, "Start", ANA);
    const got = await heard();
    assert.deepEqual([got.words, got.to, got.ts], ["fix the login", { project: "web" }, ts]);
    await slack.wait("the card to close", () => card.text === "Sent to Ana's MacBook." && !buttons(card).length);
    await slack.press(card.ts, { action_id: "dray_start", value: ts }, ANA);
    await whispered(ANA, "That one has closed");
    assert.equal(laptop.heard.length, 1);
  });

  test("starts by itself where that is what was chosen", async () => {
    policy.startsByItself = true;
    const thread = slack.say("C1", BOB, "login is broken");
    await asleep("fix it", { thread });
    laptop.awake = true;
    await register("m1");
    const got = await heard();
    assert.deepEqual([got.words, got.earlier], ["fix it", [{ who: "Person A", words: "login is broken" }]]);
  });

  test("a mention further down than one read reaches is still found", async () => {
    const thread = slack.say("C1", BOB, "one");
    for (let i = 2; i <= 60; i++) slack.say("C1", BOB, `message ${i}`, { thread });
    slack.page = 10;
    const { card } = await asleep("fix it", { thread });
    laptop.awake = true;
    await slack.press(card.ts, "Start", ANA);
    const got = await heard();
    assert.deepEqual([got.words, got.partial, got.earlier.length], ["fix it", true, 50]);
  });

  test("can be cancelled, or sent to another machine by a new mention", async () => {
    const { ts, card } = await asleep("fix it");
    await slack.press(card.ts, "Cancel", ANA);
    assert.deepEqual([card.text, await row(ts)], ["Cancelled.", null]);

    const second = await asleep("fix it again");
    const box = await fakeMachine("box");
    machines.m2 = box;
    people.ana.machines = ["m2", "m1"];
    await register("m2");
    mention("box: do it there", { thread: second.ts });
    const got = await heard(1, box);
    assert.deepEqual([got.words, got.earlier.map((e) => e.words)], ["do it there", ["@Dray fix it again"]]);
    await slack.wait("the first card to close", () => second.card.text === "Sent to box.");
  });

  test("a form sent past a waiting mention leaves it waiting", async () => {
    const thread = mention("fix it");
    await heard();
    await app.post("m1", { place: "T1/C1", thread, text: "Which?", buttons: [], step: 0, own: true });
    const question = await slack.waitFor(thread, "Which?");
    const { card } = await asleep("wake up", { thread });
    laptop.awake = true;
    await slack.press(question.ts, "Reply", ANA);
    await slack.submit(ANA, "this one");
    assert.equal((await heard(2)).words, "this one");
    assert.deepEqual(buttons(card), ["Start", "Cancel"]);
    await slack.press(card.ts, "Start", ANA);
    assert.equal((await heard(3)).words, "wake up");
  });

  test("a press on a sleeping machine's card says so", async () => {
    const thread = mention("fix it");
    await heard();
    await app.post("m1", { place: "T1/C1", thread, text: "Wants to use *Bash*", buttons: ["Allow once"], step: 0 });
    laptop.awake = false;
    await slack.press(slack.fromDray(thread)[0].ts, "Allow once", ANA);
    await whispered(ANA, "isn't answering. Press again");
  });
});

describe("a reply in one's own words", () => {
  test("goes from a form to the machine, with nothing read", async () => {
    const thread = mention("fix it");
    await heard();
    await app.post("m1", { place: "T1/C1", thread, text: "*Which name?*", buttons: [], step: 0, own: true });
    const card = await slack.waitFor(thread, "Which name?");
    assert.deepEqual(buttons(card), ["Reply"]);
    await slack.press(card.ts, "Reply", ANA);
    await slack.submit(ANA, "a < b, <@UBOB>");
    const got = await heard(2);
    assert.deepEqual([got.words, got.thread, reads().length], ["a < b, <@UBOB>", thread, 0]);

    // Never in Slack, so it is given back rather than lost.
    laptop.awake = false;
    await slack.press(card.ts, "Reply", ANA);
    await slack.submit(ANA, "call it Sky");
    await whispered(ANA, "wasn't sent:\n>call it Sky");
  });
});

describe("defaults", () => {
  const M = (id, over = {}) => ({ id, name: id, bots: [], projects: [], agents: AGENTS, ...over });
  const office = M("office", { bots: [{ id: "b1", name: "Ops" }], projects: ["web", "api"] });
  const mac = M("mac", { projects: ["web", "ios"], agents: [AGENTS[0]] });
  const go = (layers, machines = [mac, office]) => {
    const { machine, to } = resolve(layers, machines);
    return [machine.id, to];
  };

  test("a message can open with what it is for", () => {
    const all = [mac, office];
    assert.deepEqual(said("Ops: ship it: now", all), { picks: { to: { machine: "office", bot: "b1" } }, words: "ship it: now" });
    assert.deepEqual(said("ops, ship it", all), { picks: { to: { machine: "office", bot: "b1" } }, words: "ship it" });
    assert.deepEqual(said("office, Sonnet 5.6, high: go", all), { picks: { machine: "office", model: "sonnet", effort: "high", to: "task" }, words: "go" });
    for (const words of ["fix: the login", "web, api are broken", "web:", "web\nnotes: x", "no colon"]) assert.deepEqual(said(words, all), { picks: {}, words });
  });

  test("with nothing set, a new task on the machine linked last", () => {
    assert.deepEqual(go([{}, {}]), ["mac", {}]);
    assert.equal(resolve([{}], []), null);
  });

  test("the most specific wins, each setting on its own", () => {
    assert.deepEqual(go([{ project: "api" }, { machine: "mac", project: "web", effort: "low" }]), ["office", { project: "api", effort: "low" }]);
    assert.deepEqual(go([{ model: "sonnet" }, { agent: "codex", model: "gpt-6-sol" }]), ["mac", { model: "sonnet", agent: "claude_code" }]);
    assert.deepEqual(go([{ agent: "codex" }, { model: "sonnet" }]), ["office", { agent: "codex" }]);
  });

  test("a bot settles where, and naming anything else asks for a task", () => {
    const ops = { to: { machine: "office", bot: "b1" } };
    assert.deepEqual(go([{ model: "sonnet" }, ops]), ["office", { bot: "b1" }]);
    assert.deepEqual(go([{ to: "task", project: "ios" }, ops]), ["mac", { project: "ios" }]);
    assert.deepEqual(go([ops, { project: "web" }], [mac]), ["mac", { project: "web" }], "one they can't reach is passed over");
  });

  test("are the person's in the channel, the channel's, the person's, then everyone's", async () => {
    await register("m1", { bots: [{ id: "b1", name: "Ops" }], projects: ["web", "api", "ios"] });
    const set = (who, channel, shared, picks) => app.setDefaults(who, "T1", channel, shared, picks);
    const next = async (words = "go") => {
      const n = laptop.heard.length + 1;
      mention(words);
      return (await heard(n)).to;
    };
    assert.equal(await set("ana", undefined, true, { to: { machine: "m1", bot: "b1" } }), 200);
    assert.deepEqual(await next(), { bot: "b1" });
    assert.equal(await set("ana", undefined, false, { to: "task", project: "web", model: "opus" }), 200);
    assert.deepEqual(await next(), { project: "web", model: "opus", agent: "claude_code" });
    assert.equal(await set("ana", "C1", true, { project: "api" }), 200);
    assert.deepEqual(await next(), { project: "api", model: "opus", agent: "claude_code" });
    assert.equal(await set("ana", "C1", false, { project: "ios", effort: "low" }), 200);
    assert.deepEqual(await next(), { project: "ios", model: "opus", agent: "claude_code", effort: "low" });
    assert.deepEqual(await next("web: go"), { project: "web", model: "opus", agent: "claude_code", effort: "low" });

    const all = await app.defaults("ana", "T1", "C1");
    assert.deepEqual([all.maySetShared, all.channel, all.mineHere], [true, { project: "api" }, { project: "ios", effort: "low" }]);
    assert.deepEqual(all.machines.map((m) => [m.name, m.projects]), [["Ana's MacBook", ["web", "api", "ios"]]]);
  });

  test("a channel's are for owners and admins, and a member sets their own", async () => {
    assert.equal(await app.setDefaults("bob", "T1", "C1", false, {}), 403, "not connected here");
    await store.putPerson({ team: "T1", user: BOB, userId: "bob" });
    assert.equal(await app.setDefaults("bob", "T1", "C1", false, { effort: "low" }), 200);
    assert.equal(await app.setDefaults("bob", "T1", "C1", true, { effort: "low" }), 403);
    assert.equal((await app.defaults("bob", "T1")).maySetShared, false);
    policy.setsDefaults = () => true;
    assert.equal(await app.setDefaults("bob", "T1", "C1", true, { effort: "low" }), 200);
    assert.equal(await app.setDefaults("ana", "T1", "../x", true, {}), 400);
    assert.equal(await app.setDefaults("ana", "T9", "C1", true, {}), 404);
  });

  test("picks are checked for shape", () => {
    assert.deepEqual(readPicks({ to: null, project: "web" }), { project: "web" });
    for (const bad of [null, [], { to: "bot" }, { to: { machine: "m" } }, { effort: "huge" }, { project: 3 }, { note: "x" }, { model: "x".repeat(300) }]) {
      assert.equal(readPicks(bad), null, JSON.stringify(bad));
    }
  });
});

test("Slack's markup reads as plain words", () => {
  const names = namer({ UDRAY: "Dray" });
  assert.equal(plain("fix &lt;Login&gt; &amp; logout", names), "fix <Login> & logout");
  assert.equal(plain("see <https://a.co/x|the docs> in <#C1|eng>", names), "see the docs (https://a.co/x) in #eng");
  assert.equal(plain("<https://a.co|a.co> <@U2> <!here> <@U2>", names), "https://a.co @Person A @here @Person A");
  assert.equal(plain("a < b", names), "a < b");
});

describe("connecting", () => {
  let d, at;
  beforeEach(() => {
    at = Date.now();
    d = { store, site: slack.base, clientId: CLIENT_ID, clientSecret: CLIENT_SECRET, origin: "https://drayhq.test", slack: slackApi(slack.base, null), seal, open, now: () => at };
  });

  /// The browser's trip: out with a cookie, through Slack, and back.
  async function trip(out) {
    const cookie = out.headers.get("set-cookie").split(";")[0];
    const back = await fetch(out.headers.get("location"), { redirect: "manual" });
    return new Request(back.headers.get("location"), { headers: { cookie } });
  }
  const result = (res) => new URL(res.headers.get("location")).searchParams.get("result");

  test("a person is whoever Slack says is in front of the browser", async () => {
    slack.browser = BOB;
    const out = startConnect(d, "bob", "T1");
    const to = new URL(out.headers.get("location"));
    assert.deepEqual([to.searchParams.get("scope"), to.searchParams.get("team")], ["openid", "T1"]);
    assert.match(out.headers.get("set-cookie"), /HttpOnly; SameSite=Lax; Secure/);
    assert.equal(result(await finishConnect(d, await trip(out), "bob")), "connected");
    assert.deepEqual(await store.person("T1", BOB), { team: "T1", user: BOB, userId: "bob" });
    // Again as somebody else in Slack: one each way.
    slack.browser = "UBOB2";
    await finishConnect(d, await trip(startConnect(d, "bob", "T1")), "bob");
    assert.equal(await store.person("T1", BOB), null);
  });

  test("another account, another browser, a used code and a late return connect nobody", async () => {
    slack.browser = BOB;
    assert.equal(result(await finishConnect(d, await trip(startConnect(d, "bob", "T1")), "ana")), "expired");
    assert.equal(result(await finishConnect(d, await trip(startConnect(d, "bob", "T1")), null)), "expired");
    const bare = await trip(startConnect(d, "bob", "T1"));
    assert.equal(result(await finishConnect(d, new Request(bare.url), "bob")), "expired");
    const mixed = await trip(startConnect(d, "bob", "T1"));
    const other = await trip(startConnect(d, "bob", "T1"));
    assert.equal(result(await finishConnect(d, new Request(mixed.url, { headers: other.headers }), "bob")), "expired");
    const late = await trip(startConnect(d, "bob", "T1"));
    at += 11 * 60 * 1000;
    assert.equal(result(await finishConnect(d, late, "bob")), "expired");
    assert.equal(await store.person("T1", BOB), null);
    const fresh = await trip(startConnect(d, "bob", "T1"));
    assert.equal(result(await finishConnect(d, fresh, "bob")), "connected");
    assert.equal(result(await finishConnect(d, fresh, "bob")), "failed");
    // A trip to connect can't finish as one to add the app.
    assert.equal(result(await finishInstall(d, await trip(startConnect(d, "ana", "T1")), "ana", async () => true)), "expired");
    slack.browser = null;
    assert.equal(result(await finishConnect(d, await trip(startConnect(d, "bob", "T1")), "bob")), "cancelled");
    await store.dropWorkspace("T1");
    slack.browser = BOB;
    assert.equal(result(await finishConnect(d, await trip(startConnect(d, "bob", "T1")), "bob")), "not_added");
  });

  test("adding Dray asks for what the code uses, seals the token and connects who added it", async () => {
    await store.dropWorkspace("T1");
    const manages = async () => true;
    assert.equal(result(await finishInstall(d, await trip(startInstall(d, "ana", "org")), "ana", manages)), "added");
    const ws = await store.workspace("T1");
    assert.deepEqual([ws.orgId, ws.botUser, ws.addedBy], ["org", BOT_USER, "ana"]);
    assert.ok(!ws.token.includes("xoxb") && open(ws.token, "slack:T1").startsWith("xoxb-"));
    assert.deepEqual(slack.scopes, SCOPES);
    // The scopes it was given are enough for a mention under a thread.
    const thread = slack.say("C1", BOB, "broken");
    mention("fix it", { thread });
    assert.equal((await heard()).earlier.length, 1);

    assert.equal(result(await finishInstall(d, await trip(startInstall(d, "bob", "rivals")), "bob", manages)), "other_org");
    assert.equal((await store.workspace("T1")).orgId, "org");
    assert.equal(result(await finishInstall(d, await trip(startInstall(d, "ana", "org")), "ana", async () => false)), "failed");
    slack.wholeOrg = true;
    assert.equal(result(await finishInstall(d, await trip(startInstall(d, "ana", "org")), "ana", manages)), "whole_org");
  });
});

/// The promise itself. A marked word goes through everything a message can
/// meet, failures included, and must then be nowhere but Slack and the machine.
test("no word of anybody's is kept, logged or reported", async () => {
  const MARK = "xylophone";
  const thread = slack.say("C1", BOB, `${MARK} opening`);
  mention(`${MARK} fix it`, { thread });
  await heard();
  await app.post("m1", { place: "T1/C1", thread, text: `${MARK} which?`, buttons: [MARK], step: 0, own: true });
  const card = await slack.waitFor(thread, "which?");
  await slack.press(card.ts, MARK, ANA);
  await slack.press(card.ts, "Reply", ANA);
  await slack.submit(ANA, `${MARK} my own words`);
  slack.say("C1", BOB, `<@${BOT_USER}> ${MARK} stranger`);

  // Asleep, on both a mention and a form, then started.
  laptop.awake = false;
  const held = mention(`${MARK} wake up`);
  const start = await slack.waitFor(held, "isn't answering");
  await slack.press(card.ts, MARK, ANA);
  await slack.press(card.ts, "Reply", ANA);
  await slack.submit(ANA, `${MARK} lost words`);
  laptop.awake = true;
  await slack.press(start.ts, "Start", ANA);

  // Every Slack method failing in turn, and a store that throws the words back.
  for (const method of ["chat.postMessage", "chat.postEphemeral", "chat.update", "reactions.add", "conversations.replies", "views.open"]) {
    slack.broken[method] = "fatal_error";
    laptop.awake = method !== "chat.postMessage";
    mention(`${MARK} ${method}`, { thread });
    await slack.told;
    await slack.press(card.ts, "Reply", ANA);
    await app.post("m1", { place: "T1/C1", thread, text: `${MARK} answer`, edit: undefined });
    delete slack.broken[method];
  }
  laptop.awake = true;
  const real = access.name;
  access.name = async () => {
    throw new Error(`could not save ${MARK}`);
  };
  mention(`${MARK} breaks`);
  await slack.told;
  access.name = real;
  // Bodies that don't parse, signed all the same.
  const { sign } = await import("../src/lib/slack/signature.ts");
  for (const path of ["events", "interactions"]) {
    const now = String(Math.floor(Date.now() / 1000));
    const body = `payload={"${MARK}`;
    await fetch(`${slack.app}/api/slack/${path}`, { method: "POST", headers: { "x-slack-request-timestamp": now, "x-slack-signature": sign(SIGNING_SECRET, now, body) }, body });
  }
  await quiet();

  assert.ok(laptop.heard.length > 3 && laptop.heard.every((m) => m.words.includes(MARK)), "it did go through");
  assert.ok(logged.length > 5, "and failures were logged");
  const kept = JSON.stringify([...Object.values(store)].map((held) => [...held]));
  assert.ok(kept.includes(thread), "the store was looked in");
  assert.ok(!kept.includes(MARK), kept);
  assert.ok(!logged.join("\n").includes(MARK), logged.join("\n"));
  assert.deepEqual(routeError, [], "nothing reached the error report, which is given only a class and a code");
});
