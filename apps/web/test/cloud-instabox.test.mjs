import assert from "node:assert/strict";
import { after, before, describe, test } from "node:test";
import { PLAN } from "../src/lib/cloud/cloud.ts";
import { instaboxProvider } from "../src/lib/cloud/instabox.ts";
import { openInstabox } from "./fake-instabox.mjs";

/// What is Instabox's alone; the shared contract runs in cloud-provider.test.mjs.

const FILES = [
  { path: ".dray/serve-token", content: "t" },
  { path: ".dray/cloud.json", content: '{"url":"https://x/api/cloud"}' },
];

describe("instabox", () => {
  let h;
  before(async () => (h = await openInstabox({ instaboxProvider, plan: PLAN })));
  after(() => h?.close());
  const callsTo = (method, path) => h.box.calls.filter((c) => c.method === method && c.path === path);

  let made;
  test("a create starts from the saved image by name, then writes its files and publishes the port", async () => {
    made = await h.provider.create(FILES);
    const [create] = callsTo("POST", "/v1/machines");
    const image = [...h.box.snapshots.values()].find((s) => s.name === PLAN.image);
    assert.deepEqual(create.body, {
      snapshotId: image.id,
      metadata: { dray: "cloud" },
      failFast: true,
      autoSuspendAfterSeconds: 900,
    });
    assert.equal(made.url, null, "no url before the port is published");
    await h.settle();
    const box = h.box.machines.get(made.id);
    // Its files, then the mark naming it, last: what the image waits on.
    assert.deepEqual([...box.files], [...FILES.map((f) => [f.path, f.content]), [".dray/cloud-machine", made.id]]);
    assert.deepEqual(callsTo("POST", `/v1/machines/${made.id}/ports`).map((c) => c.body), [
      { port: 7317, access: "public", name: "dray-serve" },
    ]);
    assert.equal((await h.provider.get(made.id)).url, `wss://7317-${box.name}.instabox.test`);
  });

  test("every change carries a fresh Idempotency-Key, and a delete names the sandbox", async () => {
    const changes = h.box.calls.filter((c) => c.method !== "GET" && !c.path.endsWith("/exec") && !c.path.endsWith("/ports"));
    const keys = changes.map((c) => c.headers["idempotency-key"]);
    assert.ok(keys.every(Boolean));
    assert.equal(new Set(keys).size, keys.length);
  });

  test("get never asks about a name or another shape, nor answers a sandbox made for anything else", async () => {
    const before = h.box.calls.length;
    assert.equal(await h.provider.get(h.box.machines.get(made.id).name), null);
    assert.equal(h.box.calls.length, before);
    const other = await h.provider.create([]);
    await h.settle();
    h.box.machines.get(other.id).metadata = { mine: "yes" };
    assert.equal(await h.provider.get(other.id), null);
    assert.ok(!(await h.provider.list()).some((m) => m.id === other.id));
    h.box.machines.delete(other.id);
  });

  test("keepAwake renews one lease for the idle period", async () => {
    const m = await h.provider.get(made.id);
    await h.provider.keepAwake(m);
    await h.provider.keepAwake(m);
    assert.deepEqual(callsTo("PUT", `/v1/machines/${made.id}/activity-leases/dray-busy`).map((c) => c.body), [
      { ttlSeconds: 900 },
      { ttlSeconds: 900 },
    ]);
    assert.equal(h.box.machines.get(made.id).leases.size, 1);
  });

  test("a fork takes fresh metadata, so neither the tag nor the source's url, and gets its own port", async () => {
    const tagged = await h.provider.create(FILES, "nonce-9");
    await h.settle();
    const fork = await h.provider.fork(tagged);
    assert.deepEqual(callsTo("POST", `/v1/machines/${tagged.id}/fork`)[0].body, { metadata: { dray: "cloud" } });
    await h.settle();
    const forked = h.box.machines.get(fork.id);
    assert.equal(forked.metadata["dray-tag"], undefined);
    assert.equal((await h.provider.get(fork.id)).url, `wss://7317-${forked.name}.instabox.test`);
    // The files ride the copied disk; only the mark is written, naming the fork.
    assert.equal(callsTo("POST", `/v1/machines/${fork.id}/exec`).length, 1);
    assert.equal(forked.files.get(".dray/cloud-machine"), fork.id);
    await h.provider.delete(fork);
    await h.provider.delete(tagged);
    const [del] = callsTo("DELETE", `/v1/machines/${tagged.id}`);
    assert.equal(del.headers["x-confirm-delete"], tagged.id);
  });

  test("pause suspends, a second pause asks nothing, resume starts", async () => {
    const paused = await h.provider.pause(await h.provider.get(made.id));
    assert.equal(paused.state, "stopping");
    await h.provider.pause(paused);
    assert.equal(callsTo("POST", `/v1/machines/${made.id}/suspend`).length, 1);
    h.box.machines.get(made.id).state = "suspended";
    const resumed = await h.provider.resume(await h.provider.get(made.id));
    assert.equal(resumed.state, "starting");
    assert.equal(h.box.machines.get(made.id).state, "resuming");
  });

  test("usage reads the org's bill for the one sandbox, over the window asked", async () => {
    h.box.machines.get(made.id).runningSeconds = 300;
    const u = await h.provider.usage(await h.provider.get(made.id), { since: "2026-11-01T00:00:00Z", until: "2026-12-01T00:00:00Z" });
    assert.equal(u.seconds, 300);
    assert.equal(u.costUsd, 300 / 100_000);
    const [call] = callsTo("GET", "/v1/usage/machines");
    assert.equal(new URLSearchParams(call.query).get("from"), "2026-11-01T00:00:00Z");
    assert.equal(new URLSearchParams(call.query).get("q"), made.id);
  });

  test("a refused call is a ProviderError carrying Instabox's code", async () => {
    h.setState(made.id, "running");
    const m = await h.provider.get(made.id);
    await assert.rejects(h.provider.snapshot(m, "sn_taken"), { status: 400, code: "bad_request" });
    h.box.dropNext();
    await assert.rejects(h.provider.list(), { status: 502, code: "instabox_unreachable" });
  });
  test("sizes are the workspace's allowedSpecs", async () => {
    assert.deepEqual(await h.provider.sizes(), [
      { vcpus: 2, memMiB: 4096 },
      { vcpus: 4, memMiB: 8192 },
      { vcpus: 8, memMiB: 16384 },
    ]);
  });

  test("a size the image is locked to is named at create; another is made stopped, resized, then started", async () => {
    const locked = h.box.addSnapshot("locked-image", { vcpus: 4, memMiB: 8192 });
    const same = await h.provider.create(FILES, undefined, { image: "locked-image", spec: { vcpus: 4, memMiB: 8192 } });
    const big = await h.provider.create(FILES, undefined, { image: "locked-image", spec: { vcpus: 8, memMiB: 16384 } });
    const creates = callsTo("POST", "/v1/machines").slice(-2).map((c) => c.body);
    assert.deepEqual(creates[0], { snapshotId: locked.id, vcpus: 4, memMiB: 8192, metadata: { dray: "cloud" }, failFast: true, autoSuspendAfterSeconds: 900 });
    assert.deepEqual(creates[1], { snapshotId: locked.id, desiredState: "stopped", metadata: { dray: "cloud" }, failFast: true, autoSuspendAfterSeconds: 900 });
    await h.settle();
    assert.deepEqual(callsTo("PATCH", `/v1/machines/${big.id}`)[0].body, { vcpus: 8, memMiB: 16384 });
    assert.equal(callsTo("POST", `/v1/machines/${big.id}/start`).length, 1);
    assert.equal(callsTo("POST", `/v1/machines/${same.id}/start`).length, 0);
    const box = h.box.machines.get(big.id);
    assert.deepEqual(box.spec, { vcpus: 8, memMiB: 16384 });
    assert.equal(box.state, "running");
    assert.equal(box.files.size, FILES.length + 1, "files and the mark written once it runs at its size");
  });

  test("a disk asked for at create is set before the first start, with the size", async () => {
    const m = await h.provider.create(FILES, undefined, { diskGiB: 10 });
    assert.equal(callsTo("POST", "/v1/machines").at(-1).body.desiredState, "stopped");
    await h.settle();
    assert.deepEqual(callsTo("PATCH", `/v1/machines/${m.id}`)[0].body, { persistentDiskGiB: 10 });
    assert.equal(h.box.machines.get(m.id).diskGiB, 10);
    assert.equal(h.box.machines.get(m.id).state, "running");
  });

  test("a disk grows in place, and a snapshot is looked at and deleted by name", async () => {
    const m = await h.provider.create(FILES);
    await h.settle();
    await h.provider.resizeDisk(await h.provider.get(m.id), 15);
    assert.equal(h.box.machines.get(m.id).diskGiB, 15);
    assert.equal(await h.provider.snapshotState("dray-task-x"), null);
    h.setState(m.id, "off");
    await h.provider.snapshot(await h.provider.get(m.id), "dray-task-x");
    assert.equal(await h.provider.snapshotState("dray-task-x"), "ready");
    await h.provider.deleteSnapshot("dray-task-x");
    assert.equal(await h.provider.snapshotState("dray-task-x"), null);
    assert.ok(callsTo("DELETE", [...h.box.calls].map((c) => c.path).find((p) => p.startsWith("/v1/snapshots/"))).length);
  });

  test("a suspended machine is woken first, and saved once it runs", async () => {
    const m = made;
    h.setState(m.id, "suspended");
    assert.equal((await h.provider.snapshot(await h.provider.get(m.id), "dray-task-y")).state, "saving");
    assert.equal(h.box.machines.get(m.id).state, "resuming");
    assert.equal(await h.provider.snapshotState("dray-task-y"), null, "nothing saved yet");
    assert.equal((await h.provider.snapshot(await h.provider.get(m.id), "dray-task-y")).state, "saving", "still waking");
    h.setState(m.id, "running");
    await h.provider.snapshot(await h.provider.get(m.id), "dray-task-y");
    assert.equal(await h.provider.snapshotState("dray-task-y"), "saving", "saved live");
  });
});

describe("instabox on a free plan", () => {
  let h;
  before(async () => (h = await openInstabox({ instaboxProvider, plan: { ...PLAN, image: "agent-browser" }, freePlan: true })));
  after(() => h?.close());

  test("a refused idle pause is dropped, and a name no snapshot holds is a template", async () => {
    // The harness saved a snapshot under the plan's image; take it away.
    h.box.snapshots.clear();
    const m = await h.provider.create(FILES);
    const creates = h.box.calls.filter((c) => c.method === "POST" && c.path === "/v1/machines");
    assert.deepEqual(creates.map((c) => c.status), [403, 202]);
    assert.deepEqual(creates[1].body, { templateId: "agent-browser", metadata: { dray: "cloud" }, failFast: true });
    assert.equal(h.box.machines.size, 1);
    await h.settle();
    assert.equal(h.box.machines.get(m.id).files.size, FILES.length + 1);
  });

  test("a disk the free plan won't size is left as it came, and the machine still starts", async () => {
    const m = await h.provider.create(FILES, undefined, { diskGiB: 10 });
    await h.settle();
    const box = h.box.machines.get(m.id);
    assert.equal(box.state, "running");
    assert.equal(box.files.size, FILES.length + 1);
    assert.notEqual(box.diskGiB, 10);
  });
});
