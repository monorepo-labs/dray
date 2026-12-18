import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { MARK } from "../src/lib/cloud/instabox.ts";

/// The image's half of the mark the control plane writes last (#1856):
/// `dray-cloud wait-files`, as `cloud-image.sh` installs it, run for real in a
/// scratch home. A machine starts only on files written for it, never on a
/// serve token or cloud.json that was already on the disk it started from.

const IMAGE = readFileSync(new URL("../../desktop/scripts/cloud-image.sh", import.meta.url), "utf8");

describe("the image waits for its own files", { skip: process.platform === "win32" && "bash only" }, () => {
  let dir, helper;
  const ME = "m_agrdvgkekef5yxl6jwxwmnvbim";

  before(() => {
    dir = mkdtempSync(join(tmpdir(), "dray-image-"));
    const body = IMAGE.split("<<'HELPER'\n")[1].split("\nHELPER\n")[0];
    helper = join(dir, "dray-cloud");
    writeFileSync(helper, body, { mode: 0o755 });
  });
  after(() => rmSync(dir, { recursive: true, force: true }));

  /// A home holding `files` under `.dray`, on a machine whose provider says
  /// it is `identity` (none where null), after `wait-files` gave up waiting.
  function boot(name, files, identity = ME) {
    const home = join(dir, name);
    mkdirSync(join(home, ".dray"), { recursive: true });
    for (const [file, content] of Object.entries(files)) writeFileSync(join(home, ".dray", file), content);
    const id = join(home, "identity");
    if (identity) writeFileSync(id, `${identity}\n`);
    const started = Date.now();
    const run = spawnSync("bash", [helper, "wait-files"], {
      env: { ...process.env, HOME: home, DRAY_CLOUD_IDENTITY: id, DRAY_CLOUD_WAIT: "1" },
      encoding: "utf8",
    });
    assert.equal(run.status, 0, run.stderr);
    const left = (file) => (existsSync(join(home, ".dray", file)) ? readFileSync(join(home, ".dray", file), "utf8") : null);
    return { ms: Date.now() - started, token: left("serve-token"), cloud: left("cloud.json") };
  }

  test("the control plane's mark is the file the image reads", () => {
    assert.equal(MARK, ".dray/cloud-machine");
    assert.match(IMAGE, /\$STATE\/cloud-machine/);
  });

  test("files marked for this machine start it at once, and stay", () => {
    const got = boot("mine", { "serve-token": "real", "cloud.json": "{}", "cloud-machine": ME });
    assert.deepEqual([got.token, got.cloud], ["real", "{}"]);
    assert.ok(got.ms < 900, `waited ${got.ms}ms`);
  });

  test("a token and cloud.json planted in the base, unmarked, are never started on", () => {
    const got = boot("planted", { "serve-token": "attacker", "cloud.json": '{"url":"https://elsewhere"}' });
    assert.deepEqual([got.token, got.cloud], [null, null]);
    assert.ok(got.ms >= 900, "it waited for its own first");
  });

  test("nor are files marked for another machine: a base's builder, or the one a snapshot was saved from", () => {
    const got = boot("other", { "serve-token": "old", "cloud.json": "{}", "cloud-machine": "m_zzzzzzzzzzzzzzzzzzzzzzzzzz" });
    assert.deepEqual([got.token, got.cloud], [null, null]);
  });

  test("a provider that names no machine keeps the old rule: both files, whoever wrote them", () => {
    const got = boot("boat", { "serve-token": "t", "cloud.json": "{}" }, null);
    assert.deepEqual([got.token, got.cloud], ["t", "{}"]);
    assert.ok(got.ms < 900);
  });
});

/// A Cloud base takes this deploy's helper at its seal (#2096), so a base
/// made from an older image never keeps the desktop that fought lightdm for `:0`.
describe("a base build swaps in this deploy's helper", { skip: process.platform === "win32" && "bash only" }, () => {
  let dir;
  before(() => (dir = mkdtempSync(join(tmpdir(), "dray-helper-"))));
  after(() => rmSync(dir, { recursive: true, force: true }));

  test("the helper read here is the one that stands down for a display manager", async () => {
    const { imageHelper, buildScript } = await import("../src/lib/cloud/base-build.ts");
    const helper = imageHelper();
    assert.ok(helper?.startsWith("#!/usr/bin/env bash\n"));
    assert.match(helper, /display_manager && exec sleep infinity/);
    const script = buildScript("o/r", { branch: "", runtime: "", install: "", apps: [] });
    assert.ok(script.indexOf("refresh_helper\n  local out") > script.indexOf("refresh_helper() {"));
  });

  test("it keeps the machine's screen, and skips a disk with no helper", async () => {
    const { imageHelper, REFRESH_HELPER } = await import("../src/lib/cloud/base-build.ts");
    const run = (name, old) => {
      const home = join(dir, name), d = join(home, "d");
      mkdirSync(join(home, ".local/bin"), { recursive: true });
      mkdirSync(d);
      if (old) writeFileSync(join(home, ".local/bin/dray-cloud"), old);
      writeFileSync(join(d, "dray-cloud"), `${imageHelper()}\n`);
      const ran = spawnSync("bash", ["-c", `${REFRESH_HELPER}\nrefresh_helper`], { env: { ...process.env, HOME: home, D: d }, encoding: "utf8" });
      assert.equal(ran.status, 0, ran.stderr);
      const h = join(home, ".local/bin/dray-cloud");
      return existsSync(h) ? readFileSync(h, "utf8") : null;
    };
    const now = run("image", '#!/usr/bin/env bash\nSCREEN="1280x800"\nold\n');
    assert.match(now, /^SCREEN="1280x800"$/m);
    assert.match(now, /display_manager/);
    assert.equal(run("bare", null), null);
  });
});
