import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { beforeEach, describe, test } from "node:test";
import {
  cloudRoute,
  deleteMachine,
  githubToken,
  heartbeat,
  machines,
  PLAN,
  resumeMachine,
  startMachine,
  stopMachine,
} from "../src/lib/cloud/cloud.ts";
import { fakeProvider } from "../src/lib/cloud/fake.ts";
import { ProviderError } from "../src/lib/cloud/provider.ts";

/// Dray Cloud's control plane against the fake provider: what it decides on
/// its own, whatever provider is behind it. Run with `pnpm test` from apps/web.

const KEY = "client-key";
const SECRET = "cloud-secret";
const hmac = (what) => createHmac("sha256", SECRET).update(what).digest("hex");
const MACHINE_SECRET = hmac("machine");

let fake;
let route;
beforeEach(() => {
  fake = fakeProvider(PLAN);
  route = cloudRoute(() => fake.provider);
  process.env.DRAY_CLOUD_KEY = KEY;
  process.env.DRAY_CLOUD_SECRET = SECRET;
});

const ops = () => fake.calls.map((c) => c.op);
const req = (key = KEY, body) =>
  new Request("http://x/api/cloud", {
    method: "POST",
    headers: { Authorization: `Bearer ${key}` },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

/// Runs `handler` the way a route file does, with the cloud the route built.
const through = (who, handler, key) => route(who, async (r, cloud) => handler(cloud, r))(req(key), {});
const json = async (res) => ({ status: res.status, json: res.status === 204 ? null : await res.json() });

describe("route", () => {
  test("404 without a key, 500 without a secret or a provider, 401 for the wrong bearer", async () => {
    const ok = async () => Response.json({});
    process.env.DRAY_CLOUD_KEY = "";
    assert.equal((await route("client", ok)(req(), {})).status, 404);
    process.env.DRAY_CLOUD_KEY = KEY;
    assert.equal((await cloudRoute(() => null)("client", ok)(req(), {})).status, 500);
    process.env.DRAY_CLOUD_SECRET = "";
    assert.equal((await route("client", ok)(req(), {})).status, 500);
    process.env.DRAY_CLOUD_SECRET = SECRET;
    assert.equal((await route("client", ok)(req("nope"), {})).status, 401);
    assert.equal((await route("client", ok)(req(MACHINE_SECRET), {})).status, 401);
    assert.equal((await route("machine", ok)(req(KEY), {})).status, 401);
    assert.equal((await route("machine", ok)(req(MACHINE_SECRET), {})).status, 200);
  });

  test("a provider's refusal keeps 404, 409 and 429, and anything else is a 502", async () => {
    for (const [status, answered] of [[404, 404], [409, 409], [429, 429], [400, 502], [500, 502], [401, 502]]) {
      fake.failNext(new ProviderError(status, `c${status}`, "m"));
      const res = await json(await through("client", (cloud) => machines(cloud).then((b) => Response.json(b))));
      assert.deepEqual(res, { status: answered, json: { error: `c${status}`, message: "m" } });
    }
  });

  test("any other throw is not swallowed", async () => {
    const boom = route("client", async () => {
      throw new TypeError("bug");
    });
    await assert.rejects(boom(req(), {}), TypeError);
  });
});

describe("control plane", () => {
  test("lists the provider's machines with the derived serve token", async () => {
    const m = await fake.provider.create([]);
    const listed = await machines({ provider: fake.provider, serveToken: "tok", machineSecret: "s" });
    assert.deepEqual(listed, { token: "tok", machines: [m] });
  });

  test("a new machine carries the serve token and where to heartbeat", async () => {
    const res = await json(await through("client", (cloud) => startMachine(cloud, "https://drayhq.com")));
    assert.equal(res.status, 200);
    assert.deepEqual(fake.held(res.json.machine.id).files, [
      { path: ".dray/serve-token", content: hmac("serve-token") },
      { path: ".dray/cloud.json", content: JSON.stringify({ url: "https://drayhq.com/api/cloud", secret: MACHINE_SECRET }) },
    ]);
    assert.equal(fake.held(res.json.machine.id).image, "dray-cloud");
  });

  test("without the GitHub App a repo binds nothing, and no token is minted", async () => {
    delete process.env.GITHUB_APP_ID;
    const res = await json(await through("client", (cloud) => startMachine(cloud, "https://drayhq.com", { repo: "acme/app" })));
    assert.equal(res.status, 200);
    const held = fake.held(res.json.machine.id);
    assert.equal(held.tag, undefined);
    assert.equal(JSON.parse(held.files[1].content).github, undefined);
    const bad = await json(await through("client", (cloud) => startMachine(cloud, "https://drayhq.com", { repo: "../x" })));
    assert.equal(bad.status, 400);
    const token = await route("grant", async (r, cloud) => githubToken(cloud, r))(req("dgg1.x.y"), {});
    assert.equal(token.status, 404);
  });

  test("resume wakes a stopped machine and leaves a running or starting one", async () => {
    const m = await fake.provider.create([]);
    for (const state of ["running", "starting"]) {
      fake.set(m.id, state);
      fake.calls.length = 0;
      const res = await json(await through("client", (cloud) => resumeMachine(cloud, m.id)));
      assert.equal(res.json.machine.state, state);
      assert.deepEqual(ops(), ["get"]);
    }
    fake.set(m.id, "stopped");
    const res = await json(await through("client", (cloud) => resumeMachine(cloud, m.id)));
    assert.equal(res.json.machine.state, "starting");
    assert.ok(ops().includes("resume"));
  });

  test("stop pauses a machine", async () => {
    const m = await fake.provider.create([]);
    fake.set(m.id, "running");
    const res = await json(await through("client", (cloud) => stopMachine(cloud, m.id)));
    assert.deepEqual(res, { status: 200, json: { machine: { ...m, state: "stopping" } } });
  });

  test("an id the provider does not hold is not found, and its delete is still a 204", async () => {
    for (const handler of [resumeMachine, stopMachine]) {
      const res = await json(await through("client", (cloud) => handler(cloud, "m_404")));
      assert.deepEqual(res, { status: 404, json: { error: "not_found" } });
    }
    assert.equal((await through("client", (cloud) => deleteMachine(cloud, "m_404"))).status, 204);
    assert.ok(!ops().some((op) => ["resume", "pause", "delete"].includes(op)));
  });

  test("delete deletes once, and asking again is no error", async () => {
    const m = await fake.provider.create([]);
    assert.equal((await through("client", (cloud) => deleteMachine(cloud, m.id))).status, 204);
    assert.equal((await through("client", (cloud) => deleteMachine(cloud, m.id))).status, 204);
    assert.equal(ops().filter((op) => op === "delete").length, 1);
  });

  test("a busy heartbeat keeps a live machine awake; idle, stopped or unknown does nothing", async () => {
    const m = await fake.provider.create([]);
    const beat = (body) =>
      route("machine", async (r, cloud) => heartbeat(cloud, r))(req(MACHINE_SECRET, body), {});
    for (const state of ["starting", "running"]) {
      fake.set(m.id, state);
      assert.equal((await beat({ sandbox: m.id, busy: true })).status, 204);
    }
    assert.equal(fake.held(m.id).awake, 2);
    assert.equal((await beat({ sandbox: m.id, busy: false })).status, 204);
    fake.set(m.id, "stopped");
    assert.equal((await beat({ sandbox: m.id, busy: true })).status, 204);
    assert.equal((await beat({ sandbox: "m_404", busy: true })).status, 204);
    assert.equal(fake.held(m.id).awake, 2);
    assert.equal((await beat({ sandbox: m.id })).status, 400);
    assert.equal((await beat({ busy: true })).status, 400);
  });
});
