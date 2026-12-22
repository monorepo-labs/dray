import assert from "node:assert/strict";
import { after, before, describe, test } from "node:test";
import { boatProvider } from "../src/lib/cloud/boat.ts";
import { PLAN } from "../src/lib/cloud/cloud.ts";
import { fakeProvider } from "../src/lib/cloud/fake.ts";
import { instaboxProvider } from "../src/lib/cloud/instabox.ts";
import { fakeBoat } from "./fake-boat.mjs";
import { openInstabox } from "./fake-instabox.mjs";

/// Every Dray Cloud provider against one contract, so a new provider is
/// added by passing this file a harness for it. Then what is Boat's alone.
/// Run with `pnpm test` from apps/web.

const FILES = [{ path: ".dray/serve-token", content: "t" }];

/// A harness: the provider, a way to move a machine's state as its provider
/// would, a way to run its meter, and `settle` for work left in the background.
function contract(name, open) {
  describe(`${name} keeps the provider contract`, () => {
    let h;
    before(async () => (h = await open()));
    after(() => h?.close());

    let made;
    test("create answers a starting machine, and lists it", async () => {
      made = await h.provider.create(FILES);
      assert.equal(made.state, "starting");
      assert.equal(typeof made.id, "string");
      const listed = await h.provider.list();
      assert.deepEqual(listed.map((m) => m.id), [made.id]);
      await h.settle();
    });

    test("get finds a machine it made and nothing else", async () => {
      assert.equal((await h.provider.get(made.id))?.id, made.id);
      assert.equal(await h.provider.get("nope"), null);
    });

    test("a running machine has its url", async () => {
      h.setState(made.id, "running");
      const m = await h.provider.get(made.id);
      assert.equal(m.state, "running");
      assert.match(m.url, /^wss:\/\//);
    });

    test("keepAwake on a running machine is taken", async () => {
      await h.provider.keepAwake(await h.provider.get(made.id));
    });

    test("pause stops it, resume starts it again", async () => {
      const paused = await h.provider.pause(await h.provider.get(made.id));
      assert.equal(paused.id, made.id);
      assert.ok(["stopping", "stopped"].includes(paused.state), paused.state);
      h.setState(made.id, "stopped");
      const stopped = await h.provider.get(made.id);
      const resumed = await h.provider.resume(stopped);
      assert.equal(resumed.state, "starting");
      assert.equal(resumed.url, stopped.url, "a resume keeps the machine's address");
      await h.settle();
    });

    test("usage reads the meter", async () => {
      h.setState(made.id, "running");
      h.meter(made.id, 120);
      const u = await h.provider.usage(await h.provider.get(made.id), { since: "2026-11-01T00:00:00Z" });
      assert.equal(u.seconds, 120);
      assert.equal(u.since, "2026-11-01T00:00:00Z");
      assert.ok(u.costUsd > 0);
      assert.equal(u.running, true);
    });

    test("snapshot saves under the name asked", async () => {
      const s = await h.provider.snapshot(await h.provider.get(made.id), "dray-cloud-next");
      assert.equal(s.name, "dray-cloud-next");
      assert.ok(["saving", "ready"].includes(s.state), s.state);
    });

    let fork;
    test("fork is a new machine of its own, listed beside its source", async () => {
      fork = await h.provider.fork(await h.provider.get(made.id));
      assert.notEqual(fork.id, made.id);
      assert.equal(fork.state, "starting");
      const ids = (await h.provider.list()).map((m) => m.id).sort();
      assert.deepEqual(ids, [made.id, fork.id].sort());
      await h.settle();
    });

    test("a tag finds the machine made with it, never its fork, until it is deleted", async () => {
      const tagged = await h.provider.create(FILES, "nonce-1");
      await h.settle();
      assert.equal((await h.provider.tagged("nonce-1"))?.id, tagged.id);
      assert.equal(await h.provider.tagged("nonce-2"), null);
      const forked = await h.provider.fork(tagged);
      await h.settle();
      assert.equal((await h.provider.tagged("nonce-1"))?.id, tagged.id, "the fork carries no tag");
      await h.provider.delete(forked);
      await h.provider.delete(tagged);
      assert.equal(await h.provider.tagged("nonce-1"), null);
    });

    test("delete takes the machine off the list for good", async () => {
      await h.provider.delete(await h.provider.get(fork.id));
      assert.equal(await h.provider.get(fork.id), null);
      assert.deepEqual((await h.provider.list()).map((m) => m.id), [made.id]);
    });
  });
}

contract("fake", async () => {
  const fake = fakeProvider(PLAN);
  return {
    provider: fake.provider,
    setState: fake.set,
    meter: (id, seconds) => {
      fake.set(id, "running");
      fake.tick(seconds);
    },
    settle: async () => {},
    close: () => {},
  };
});

const BOAT_STATES = { starting: "provisioning", running: "ready", stopped: "archived" };

/// Boat behind the fake boat server, which refuses what boat's OpenAPI file refuses.
async function openBoat() {
  const boat = await fakeBoat({ key: "k", org: "o" });
  const pending = [];
  const provider = boatProvider({
    apiKey: "k",
    apiUrl: boat.url,
    org: "o",
    plan: PLAN,
    background: (task) => pending.push(task()),
  });
  return {
    boat,
    provider,
    setState: (id, state) => (boat.sandboxes.get(id).state = BOAT_STATES[state]),
    meter: (id, seconds) => (boat.sandboxes.get(id).usedSeconds = seconds),
    settle: async () => {
      while (pending.length) await pending.shift();
    },
    close: () => boat.close(),
  };
}

contract("boat", openBoat);
contract("instabox", () => openInstabox({ instaboxProvider, plan: PLAN }));

describe("boat", () => {
  let h;
  before(async () => (h = await openBoat()));
  after(() => h?.close());
  const callsTo = (method, path) => h.boat.calls.filter((c) => c.method === method && c.path === path);

  test("a create's url comes off the hosted port before boat assigns a subdomain", async () => {
    const m = await h.provider.create(FILES);
    const s = h.boat.sandboxes.get(m.id);
    assert.equal(m.url, `wss://${s.subdomain}-7317.on.boat.dev`);
    await h.settle();
  });

  test("get never asks boat about an id of another shape, nor returns an unlabelled sandbox", async () => {
    const before = h.boat.calls.length;
    assert.equal(await h.provider.get("m_1"), null);
    assert.equal(h.boat.calls.length, before);
    const other = h.boat.add({ labels: { other: "x" }, state: "ready" });
    assert.equal(await h.provider.get(other.id), null);
    assert.ok(!(await h.provider.list()).some((m) => m.id === other.id));
  });

  test("a fork is labelled again and its port hosted, since it takes neither", async () => {
    const source = (await h.provider.list())[0];
    const fork = await h.provider.fork(source);
    assert.deepEqual(callsTo("POST", `/sandboxes/${source.id}/fork`).map((c) => c.body), [
      { labels: { dray: "cloud" }, ttlSeconds: 900 },
    ]);
    assert.equal(fork.url, null);
    await h.settle();
    assert.deepEqual(callsTo("POST", `/sandboxes/${fork.id}/host`).map((c) => c.body), [
      { port: 7317, public: true, localhost: true },
    ]);
    assert.deepEqual(h.boat.sandboxes.get(fork.id).labels, { dray: "cloud" });
  });

  test("snapshot saves in the org, usage passes its window", async () => {
    const m = (await h.provider.list())[0];
    await h.provider.snapshot(m, "next");
    const [save] = callsTo("POST", "/saved-snapshots");
    assert.deepEqual(save.body, { sandboxId: m.id, name: "next" });
    assert.equal(save.org, "o");
    await h.provider.usage(m, { since: "2026-11-01T00:00:00Z", until: "2026-12-01T00:00:00Z" });
    const [usage] = callsTo("GET", `/sandboxes/${m.id}/usage`);
    assert.equal(usage.query, "?since=2026-11-01T00%3A00%3A00Z&until=2026-12-01T00%3A00%3A00Z");
  });

  test("a refused call is a ProviderError carrying boat's code", async () => {
    const m = (await h.provider.list())[0];
    await assert.rejects(h.provider.snapshot(m, "Not A Name"), { status: 400, code: "invalid_name" });
    h.boat.dropNext();
    await assert.rejects(h.provider.list(), { status: 502, code: "boat_unreachable" });
  });
});
