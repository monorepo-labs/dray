import { createHmac, randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";

/// A stand-in for Slack, as its docs say it behaves (read 2026-12-22): the Web
/// API methods Dray calls, both sign-in pages, and signed events, presses and
/// forms posted to the app, tried again as Slack does where it gets no answer.
///
/// State a test sets: `browser` (who is signed in to Slack where a page
/// opens), `unlisted` (the thread-reading limits of an app outside the
/// Marketplace), `broken` (method → error), `limited` (method → 429s to give).
///
/// On its own, for a site and a machine that are real:
///
///   SLACK_APP=http://127.0.0.1:3000 node test/fake-slack.mjs 7420
///   curl -s localhost:7420/fake/say -d '{"channel":"C1","user":"UANA","text":"<@UDRAY> fix it"}'
///   curl -s localhost:7420/fake/press -d '{"ts":"<ts>","label":"Allow once","user":"UANA"}'
///   curl -s localhost:7420/fake/submit -d '{"user":"UANA","text":"call it Sky"}'
///   curl -s localhost:7420/fake/posts

export const CLIENT_ID = "1.2";
export const CLIENT_SECRET = "fake-client-secret";
export const SIGNING_SECRET = "fake-signing-secret";
export const BOT_USER = "UDRAY";
export const TEAM = "T1";

const FORM_ONLY = new Set(["conversations.replies", "oauth.v2.access", "openid.connect.token"]);
const NO_TOKEN = new Set(["oauth.v2.access", "openid.connect.token"]);
const HISTORY = ["channels:history", "groups:history"];
const NEEDS = {
  "chat.postMessage": ["chat:write"],
  "chat.postEphemeral": ["chat:write"],
  "chat.update": ["chat:write"],
  "reactions.add": ["reactions:write"],
  "conversations.replies": HISTORY,
};

/// `app` is the site; `retryAfter` stands in for Slack's minutes between tries.
export async function fakeSlack({ app = null, port = 0, retryAfter = [0, 50, 100], team = TEAM } = {}) {
  const posts = [];
  const reactions = [];
  const calls = [];
  const deliveries = [];
  const tokens = new Map();
  const codes = new Map();
  const triggers = new Map();
  const read = [];
  let views = [];
  let next = 0;

  const id = () => ++next;
  const newTs = () => `17000${String(10000 + (fake.port % 50000)).padStart(5, "0")}.${String(id()).padStart(6, "0")}`;

  const fake = { posts, reactions, calls, deliveries, app, team, browser: "UANA", unlisted: false, broken: {}, limited: {}, scopes: null };

  async function send(path, type, body) {
    const timestamp = String(Math.floor(Date.now() / 1000));
    const signature = `v0=${createHmac("sha256", SIGNING_SECRET).update(`v0:${timestamp}:${body}`).digest("hex")}`;
    const tries = path.endsWith("events") ? retryAfter : [0];
    for (const [n, wait] of tries.entries()) {
      await new Promise((r) => setTimeout(r, wait));
      let status = 0;
      try {
        const said = await fetch(`${fake.app}${path}`, {
          method: "POST",
          headers: {
            "content-type": type,
            "x-slack-request-timestamp": timestamp,
            "x-slack-signature": signature,
            ...(n > 0 && { "x-slack-retry-num": String(n), "x-slack-retry-reason": "http_error" }),
          },
          body,
          signal: AbortSignal.timeout(3000),
        });
        status = said.status;
        await said.text();
      } catch {}
      deliveries.push({ path, status, retry: n });
      if (status >= 200 && status < 300) return true;
    }
    return false;
  }

  /// Any event, for shapes `say` does not make.
  fake.event = (event, over = {}) =>
    send("/api/slack/events", "application/json", JSON.stringify({ token: "x", team_id: team, api_app_id: "A1", type: "event_callback", event_id: `Ev${id()}`, event_time: 1, event, ...over }));

  /// Somebody writes. Only a message naming Dray is told to the app.
  fake.say = (channel, user, text, { thread, ...extra } = {}) => {
    const ts = newTs();
    posts.push({ channel, ts, thread: thread ?? ts, user, text, ...extra });
    if (text.includes(`<@${BOT_USER}>`)) {
      fake.told = fake.event({ type: "app_mention", user, text, ts, channel, event_ts: ts, team, ...(thread && { thread_ts: thread }), ...extra });
    }
    return ts;
  };

  const interact = (payload) => send("/api/slack/interactions", "application/x-www-form-urlencoded", new URLSearchParams({ payload: JSON.stringify(payload) }).toString());

  fake.buttons = (post) => (post.blocks ?? []).flatMap((b) => b.elements ?? []);

  /// Presses the button reading `label`, or one no longer there given whole.
  fake.press = (ts, label, user) => {
    const post = posts.find((p) => p.ts === ts);
    const button = typeof label === "object" ? label : fake.buttons(post).find((b) => b.text.text === label);
    if (!button) throw new Error(`no button ${label} on ${JSON.stringify(post)}`);
    const trigger_id = `tr${id()}`;
    triggers.set(trigger_id, { user, at: Date.now() });
    return interact({
      type: "block_actions",
      team: { id: team },
      user: { id: user, team_id: team },
      channel: { id: post.channel },
      trigger_id,
      container: { type: "message", message_ts: ts, channel_id: post.channel, thread_ts: post.thread, is_ephemeral: !!post.onlyFor },
      // Slack sends Dray's own message along, words and all.
      message: { ts, thread_ts: post.thread, user: BOT_USER, text: post.text, blocks: post.blocks },
      actions: [{ type: "button", action_id: button.action_id, block_id: "b", value: button.value, action_ts: "1.0" }],
    });
  };

  /// Fills in the form open in front of `user` and sends it.
  fake.submit = (user, text) => {
    const open = views.findLast((v) => v.user === user);
    if (!open) throw new Error(`no form open for ${user}`);
    views = views.filter((v) => v !== open);
    return interact({
      type: "view_submission",
      team: { id: team },
      user: { id: user, team_id: team },
      view: { ...open.view, id: open.id, state: { values: { words: { words: { type: "plain_text_input", value: text } } } } },
    });
  };

  fake.fromDray = (thread) => posts.filter((p) => p.user === BOT_USER && p.thread === thread);
  fake.wait = async (what, find) => {
    for (let i = 0; i < 500; i++) {
      const found = await find();
      if (found) return found;
      await new Promise((r) => setTimeout(r, 10));
    }
    throw new Error(`never saw ${what}; posts were ${JSON.stringify(posts, null, 1)}`);
  };
  fake.waitFor = (thread, text) => fake.wait(text, () => fake.fromDray(thread).find((p) => p.text.includes(text)));

  /// As if a minute had passed.
  fake.forgetReads = () => void read.splice(0);

  /// A bot token, as an install hands out.
  fake.token = (scopes = [...HISTORY, "app_mentions:read", "chat:write", "chat:write.customize", "reactions:write"]) => {
    const token = `xoxb-${randomBytes(12).toString("hex")}`;
    tokens.set(token, new Set(scopes));
    return token;
  };

  function method(name, token, form, args) {
    calls.push({ method: name, args });
    if (fake.limited[name] > 0) {
      fake.limited[name]--;
      return { wait: 1 };
    }
    if (fake.broken[name]) return { error: fake.broken[name] };
    if (FORM_ONLY.has(name) && !form) return { error: "invalid_arguments" };
    if (!NO_TOKEN.has(name)) {
      const scopes = tokens.get(token);
      if (!scopes) return { error: "invalid_auth" };
      if (NEEDS[name] && !NEEDS[name].some((s) => scopes.has(s))) return { error: "missing_scope" };
    }
    switch (name) {
      case "chat.postMessage": {
        const said = args.markdown_text ?? args.text;
        if (!said) return { error: "no_text" };
        if (args.markdown_text && args.blocks) return { error: "markdown_text_conflict" };
        if (said.length > 12000) return { error: "msg_too_long" };
        const ts = newTs();
        posts.push({ channel: args.channel, ts, thread: args.thread_ts ?? ts, user: BOT_USER, bot_id: "BDRAY", text: said, blocks: args.blocks, as: args.username });
        return { channel: args.channel, ts };
      }
      case "chat.postEphemeral": {
        const ts = newTs();
        posts.push({ channel: args.channel, ts, thread: args.thread_ts, user: BOT_USER, text: args.text, blocks: args.blocks, onlyFor: args.user });
        return { message_ts: ts };
      }
      case "chat.update": {
        const post = posts.find((p) => p.ts === args.ts && p.channel === args.channel);
        if (!post) return { error: "message_not_found" };
        if (post.user !== BOT_USER || post.onlyFor) return { error: "cant_update_message" };
        Object.assign(post, { text: args.text, blocks: args.blocks });
        return { channel: args.channel, ts: args.ts };
      }
      case "reactions.add":
        if (reactions.some((r) => r.ts === args.timestamp && r.name === args.name)) return { error: "already_reacted" };
        reactions.push({ ts: args.timestamp, name: args.name });
        return {};
      case "conversations.replies": {
        // One read a minute for a workspace, and 15 messages in it.
        if (fake.unlisted && read.length && Date.now() - read.at(-1) < 60_000) return { wait: 60 };
        read.push(Date.now());
        const inclusive = args.inclusive === "true";
        const from = args.oldest ?? "0";
        const to = args.latest ?? "9";
        const all = posts.filter(
          (p) =>
            p.channel === args.channel &&
            p.thread === args.ts &&
            !p.onlyFor &&
            (inclusive ? p.ts >= from && p.ts <= to : p.ts > from && p.ts < to),
        );
        if (!posts.some((p) => p.ts === args.ts)) return { error: "thread_not_found" };
        const limit = Math.min(Number(args.limit ?? 1000), fake.unlisted ? 15 : (fake.page ?? 1000));
        const at = args.cursor ? Number(Buffer.from(args.cursor, "base64").toString()) : 0;
        const more = at + limit < all.length;
        const messages = all.slice(at, at + limit).map(({ onlyFor, thread, channel, ...m }) => ({ type: "message", thread_ts: thread, ...m }));
        return { messages, has_more: more, response_metadata: { next_cursor: more ? Buffer.from(String(at + limit)).toString("base64") : "" } };
      }
      case "views.open": {
        const trigger = triggers.get(args.trigger_id);
        if (!trigger) return { error: "invalid_trigger_id" };
        triggers.delete(args.trigger_id);
        if (Date.now() - trigger.at > 3000) return { error: "expired_trigger_id" };
        views.push({ id: `V${id()}`, user: trigger.user, view: args.view });
        return { view: args.view };
      }
      case "oauth.v2.access":
      case "openid.connect.token": {
        if (args.client_id !== CLIENT_ID || args.client_secret !== CLIENT_SECRET) return { error: "bad_client_secret" };
        const code = codes.get(args.code);
        codes.delete(args.code);
        if (!code || code.method !== name) return { error: "invalid_code" };
        if (code.redirect !== args.redirect_uri) return { error: "bad_redirect_uri" };
        if (name === "oauth.v2.access") {
          fake.scopes = code.scope.split(",");
          return {
            access_token: fake.token(fake.scopes),
            token_type: "bot",
            scope: code.scope,
            bot_user_id: BOT_USER,
            app_id: "A1",
            team: { id: team, name: "Acme" },
            enterprise: null,
            is_enterprise_install: !!fake.wholeOrg,
            authed_user: { id: code.user },
          };
        }
        const claims = { iss: "https://slack.com", sub: code.user, aud: CLIENT_ID, "https://slack.com/team_id": team, "https://slack.com/user_id": code.user };
        const part = (o) => Buffer.from(JSON.stringify(o)).toString("base64url");
        return { access_token: "xoxp-x", token_type: "Bearer", id_token: `${part({ alg: "RS256" })}.${part(claims)}.sig` };
      }
      default:
        return { error: "unknown_method" };
    }
  }

  /// Slack's own page, agreed to at once by whoever `browser` is.
  function agree(url, method, res) {
    const p = url.searchParams;
    const back = new URL(p.get("redirect_uri"));
    back.searchParams.set("state", p.get("state"));
    if (p.get("client_id") !== CLIENT_ID) return res.writeHead(400).end("bad client");
    if (fake.browser === null) back.searchParams.set("error", "access_denied");
    else {
      const code = `c${id()}`;
      codes.set(code, { method, user: fake.browser, redirect: p.get("redirect_uri"), scope: p.get("scope") });
      back.searchParams.set("code", code);
    }
    res.writeHead(302, { location: back.toString() }).end();
  }

  function control(verb, body) {
    if (verb === "say") return { ts: fake.say(body.channel, body.user, body.text, { thread: body.thread }) };
    if (verb === "press") return void fake.press(body.ts, body.label, body.user) ?? {};
    if (verb === "submit") return void fake.submit(body.user, body.text) ?? {};
    if (verb === "set") return Object.assign(fake, body) && {};
    return {
      posts: posts.map((p) => ({
        ...p,
        blocks: undefined,
        buttons: fake.buttons(p).map((b) => b.text.text),
        links: fake.buttons(p).flatMap((b) => b.url ?? []),
        reactions: reactions.filter((r) => r.ts === p.ts).map((r) => r.name),
      })),
      forms: views.map((v) => v.user),
      deliveries,
    };
  }

  const server = createServer(async (req, res) => {
    const url = new URL(req.url, "http://slack");
    if (url.pathname === "/oauth/v2/authorize") return agree(url, "oauth.v2.access", res);
    if (url.pathname === "/openid/connect/authorize") return agree(url, "openid.connect.token", res);
    let raw = "";
    for await (const chunk of req) raw += chunk;
    const form = (req.headers["content-type"] ?? "").startsWith("application/x-www-form-urlencoded");
    const json = (status, body, headers = {}) => res.writeHead(status, { "content-type": "application/json", ...headers }).end(JSON.stringify(body));
    const api = /^\/api\/(.+)$/.exec(url.pathname)?.[1];
    if (api) {
      const args = form ? Object.fromEntries(new URLSearchParams(raw)) : JSON.parse(raw || "{}");
      const said = method(api, (req.headers.authorization ?? "").replace("Bearer ", ""), form, args);
      if (said.wait) return json(429, { ok: false, error: "ratelimited" }, { "retry-after": String(said.wait) });
      return json(200, said.error ? { ok: false, error: said.error } : { ok: true, ...said });
    }
    try {
      json(200, control(url.pathname.replace("/fake/", ""), JSON.parse(raw || "{}")));
    } catch (e) {
      json(400, { error: e.message });
    }
  });
  await new Promise((r) => server.listen(port, "127.0.0.1", r));
  fake.port = server.address().port;
  fake.base = `http://127.0.0.1:${fake.port}`;
  fake.stop = () => {
    server.closeAllConnections();
    return new Promise((r) => server.close(r));
  };
  return fake;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const fake = await fakeSlack({ app: process.env.SLACK_APP ?? "http://127.0.0.1:3000", port: Number(process.argv[2] ?? 7420), retryAfter: [0, 60_000, 300_000] });
  console.log(`a fake Slack on ${fake.base}, posting to ${fake.app}`);
}
