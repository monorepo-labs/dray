import { readFileSync } from "node:fs";
import path from "node:path";
import type { PoolClient } from "pg";
import { pool } from "../db.ts";
import { pushAccess, RepoRefused } from "./github.ts";
import { appConfigured, mintToken } from "./github-app.ts";
import { closeBuildRun, seenBuild } from "./meter.ts";
import { type Machine, type Provider, ProviderError } from "./provider.ts";
import { open } from "./vault.ts";

/// Builds a project's Cloud base (#1810): a machine from the Cloud image runs
/// the setup as one script in the background, and every `advanceBuild` reads
/// its progress back into `cloud_base_build`. The machine is metered like a
/// task's: `startBuild` admits it as a `machine_run`, every advance counts it
/// on, and it ends when the build does. Nothing waits on the machine in
/// a request, so a build outlives any one function's time limit: the route's
/// `after` loop and every read of a building project move it on. Plain Node.

export type App = { name: string; path: string; enabled: boolean; build: string; test: string };
export type Step = { name: string; detail: string | null; state: "done" | "running" | "failed" | "waiting"; ms: number | null };
type Setup = { branch: string; runtime: string; install: string; apps: App[] };

/// Outside `$HOME`, so the seal's audit never reads the log, and removed
/// before the snapshot.
const DIR = "/tmp/dray-base";
const LOG_LINES = 300;
const LINE_MAX = 400;
const TIMEOUT_MS = 90 * 60_000;
/// Where a task machine looks for its clone (`CLONE_DIR` in projects.rs), so
/// one started from the base finds the checkout already there.
const CLONE_DIR = "dray";

/// An app as a step names it: `@dray/web` reads as `web`.
const short = (name: string) => name.split("/").pop() || name;

/// Single-quoted for a shell.
const q = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;

/// The commands that bring the machine's runtime to what the setup names,
/// read off the label `detect_cloud_setup` writes: "Node 22.19 · pnpm 10.4",
/// "Rust", "Go". Anything it can't read is left to the image.
export function runtimeScript(runtime: string): string {
  const out: string[] = [];
  for (const part of runtime.split("·").map((p) => p.trim().toLowerCase()).filter(Boolean)) {
    const [tool, version = ""] = part.split(/\s+/);
    const v = /^[0-9][0-9.]*$/.test(version) ? version : "";
    if (tool === "node") out.push(`use_node ${q(v)}`);
    else if (tool === "pnpm") out.push(v ? `use_npm_global pnpm ${q(v)}` : `echo "pnpm $(pnpm --version)"`);
    else if (tool === "yarn") out.push(`corepack enable --install-directory "$HOME/.local/bin" yarn && yarn --version`);
    else if (tool === "bun") out.push(`command -v bun >/dev/null || curl -fsSL https://bun.sh/install | bash; bun --version`);
    else if (tool === "npm") out.push(`echo "npm $(npm --version)"`);
    else if (tool === "rust") out.push("cargo --version");
    else if (tool === "go") out.push("use_go");
    else if (tool === "python") out.push("python3 --version");
  }
  return out.join("\n") || "true";
}

type Planned = { step: Step; run: string | null };

/// A build's steps in order, each with the shell it runs on the machine, or
/// null for the two the site does itself: the machine, and the snapshot.
export function buildPlan(slug: string, p: Setup): Planned[] {
  const on = p.apps.filter((a) => a.enabled);
  const tests = on.filter((a) => a.test);
  const step = (name: string, detail: string | null): Step => ({ name, detail, state: "waiting", ms: null });
  return [
    { step: step("Machine", null), run: null },
    { step: step("Clone", `${slug} @ ${p.branch || "main"}`), run: "clone" },
    ...(p.runtime ? [{ step: step("Runtime", p.runtime), run: runtimeScript(p.runtime) }] : []),
    ...(p.install ? [{ step: step("Install", p.install), run: p.install }] : []),
    ...on.filter((a) => a.build).map((a) => ({ step: step(`Build ${short(a.name)}`, a.build), run: a.build })),
    ...(tests.length
      ? [{ step: step("Test", tests.map((a) => short(a.name)).join(" · ")), run: tests.map((a) => `(${a.test})`).join(" && ") }]
      : []),
    { step: step("Snapshot", null), run: null },
  ];
}

/// The image's `dray-cloud` helper as this deploy's cloud-image.sh writes it,
/// its desktop size left as `__SCREEN__`. A base built from an older image
/// takes the newer helper at its seal, so a fix to it (#2096) needs no re-save
/// of the image. Null where the file did not ship, and the base keeps its own.
export function imageHelper(): string | null {
  try {
    const image = readFileSync(path.join(process.cwd(), "../desktop/scripts/cloud-image.sh"), "utf8");
    return image.split("<<'HELPER'\n")[1]?.split("\nHELPER\n")[0] ?? null;
  } catch {
    return null;
  }
}

/// Swaps in the helper `launch` left beside the script, keeping the machine's
/// desktop size. A move, never a write in place: bash reads a running script
/// as it goes, and `dray-cloud desktop` runs for the machine's life.
export const REFRESH_HELPER = `refresh_helper() {
  local h="$HOME/.local/bin/dray-cloud" new="$D/dray-cloud" screen
  [ -f "$h" ] && [ -s "$new" ] || return 0
  screen=$(sed -n 's/^SCREEN="\\([0-9x]*\\)"$/\\1/p' "$h")
  sed "s/__SCREEN__/\${screen:-1920x1080}/" "$new" >"$h.tmp" && chmod 755 "$h.tmp" && mv "$h.tmp" "$h"
}`;

/// The script the machine runs. It records `<step> start|done|fail <ms>` to
/// `progress`, writes every step's output to `log`, seals the disk under the
/// Snapshot step, and ends with `sealed` or `end fail`. Env and the clone
/// token come in a file it reads and deletes before anything else runs.
export function buildScript(slug: string, p: Setup): string {
  const plan = buildPlan(slug, p);
  const dest = `$HOME/${CLONE_DIR}/${slug.split("/")[1]}`;
  const snap = plan.length - 1;
  const steps = plan
    .map((s, i) => [s, i] as const)
    .filter(([s]) => s.run !== null)
    // The token goes with the clone, before any of the project's own commands run.
    .map(([s, i]) => (s.run === "clone" ? `step ${i} ${q(s.step.name)} clone\nunset DRAY_GIT_TOKEN` : `step ${i} ${q(s.step.name)} bash -c ${q(s.run!)}`));
  return `#!/usr/bin/env bash
# Dray Cloud base build for ${slug}, written by the control plane.
set -u
D=${DIR}
mkdir "$D/lock" 2>/dev/null || exit 0
. "$D/secrets"; rm -f "$D/secrets"
exec >>"$D/log" 2>&1 </dev/null
eval "$("$HOME/.local/bin/dray-cloud" env)"
export CI=1
P="$D/progress"
DEST="${dest}"
now() { date +%s%3N; }
step() {
  local i=$1 name=$2; shift 2
  echo "$i start $(now)" >>"$P"
  printf '\\n%s\\n' "$name"
  if ( cd "$DEST" 2>/dev/null || cd "$HOME"; "$@" ); then echo "$i done $(now)" >>"$P"
  else local code=$?; echo "$i fail $(now) $code" >>"$P"; echo "end fail" >>"$P"; exit 1; fi
}
clone() {
  mkdir -p "$(dirname "$DEST")" && rm -rf "$DEST"
  if [ -n "\${DRAY_GIT_TOKEN:-}" ]; then
    # By env, never argv or a file: nothing of the token is left on the disk.
    GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=http.https://github.com/.extraheader \\
      GIT_CONFIG_VALUE_0="AUTHORIZATION: basic $(printf 'x-access-token:%s' "$DRAY_GIT_TOKEN" | base64 -w0)" \\
      git clone --branch ${q(p.branch || "main")} https://github.com/${slug}.git "$DEST"
  else
    git clone --branch ${q(p.branch || "main")} https://github.com/${slug}.git "$DEST"
  fi
}
use_node() {
  local want=$1 have; have=$(node -v 2>/dev/null | sed 's/^v//')
  case "$have" in "$want"|"$want".*) echo "Node $have"; return ;; esac
  [ -n "$want" ] || { echo "Node $have"; return; }
  local v; v=$(curl -fsSL https://nodejs.org/dist/index.json | jq -r --arg w "v$want" '[.[] | .version | select(. == $w or startswith($w + "."))][0] // empty')
  [ -n "$v" ] || { echo "No Node.js release matches $want"; return 1; }
  local share="$HOME/.local/share/node" tmp; tmp=$(mktemp -d)
  curl -fsSL "https://nodejs.org/dist/$v/node-$v-linux-x64.tar.xz" | tar -xJ -C "$tmp" --strip-components 1 || return 1
  rm -rf "$share" && mv "$tmp" "$share"
  for b in node npm npx corepack; do ln -sf "$share/bin/$b" "$HOME/.local/bin/$b"; done
  echo "Node $(node -v)"
}
use_npm_global() {
  local have; have=$("$1" --version 2>/dev/null)
  case "$have" in "$2"|"$2".*) echo "$1 $have"; return ;; esac
  npm install -g --silent "$1@$2" && echo "$1 $("$1" --version)"
}
use_go() {
  command -v go >/dev/null && { go version; return; }
  local v; v=$(curl -fsSL 'https://go.dev/dl/?mode=json' | jq -r '.[0].version')
  curl -fsSL "https://go.dev/dl/$v.linux-amd64.tar.gz" | tar -xz -C "$HOME/.local/share" || return 1
  ln -sf "$HOME/.local/share/go/bin/go" "$HOME/.local/bin/go" && go version
}
${REFRESH_HELPER}
seal() {
  refresh_helper
  local out; out=$("$HOME/.local/bin/dray-cloud" seal 2>&1) && { echo "$out"; return 0; }
  # The audit's file sweep also reads the checkout and package caches, whose
  # sample keys and .env files are the project's own: only a login fails it.
  local caches="$DEST/ $HOME/.local/share/pnpm/ $HOME/.cache/ $HOME/.npm/ $HOME/.cargo/registry/ $HOME/go/pkg/ $HOME/.bun/"
  local left; left=$(printf '%s\\n' "$out" | grep -E '^found' | while IFS= read -r line; do
    keep=1; for c in $caches; do case "$line" in *"$c"*) keep=0 ;; esac; done
    [ $keep = 1 ] && echo "$line"; done)
  if [ -n "$left" ]; then echo "$out"; return 1; fi
  echo "Sealed."
}
export -f use_node use_npm_global use_go
${steps.join("\n")}
step ${snap} Snapshot seal
echo sealed >>"$P"
`;
}

/// What the machine is handed before the script starts: the setup's env, and
/// the clone token where there is one.
function secrets(env: Record<string, string>, token: string | null): string {
  const lines = Object.entries(env).map(([k, v]) => `export ${k}=${q(v)}`);
  if (token) lines.push(`export DRAY_GIT_TOKEN=${q(token)}`);
  return `${lines.join("\n")}\n`;
}

/// Reads `progress` onto the planned steps.
export function readProgress(steps: Step[], progress: string): { steps: Step[]; sealed: boolean; failed: boolean } {
  const out = steps.map((s) => ({ ...s }));
  const started = new Map<number, number>();
  let sealed = false;
  let failed = false;
  for (const line of progress.split("\n")) {
    const [a, b, c] = line.trim().split(" ");
    if (a === "sealed") sealed = true;
    else if (a === "end" && b === "fail") failed = true;
    const i = Number(a);
    if (!Number.isInteger(i) || !out[i]) continue;
    const t = Number(c);
    if (b === "start") {
      started.set(i, t);
      out[i] = { ...out[i], state: "running", ms: null };
    } else if (b === "done" || b === "fail") {
      const from = started.get(i);
      out[i] = { ...out[i], state: b === "done" ? "done" : "failed", ms: from === undefined ? null : Math.max(0, t - from) };
    }
  }
  return { steps: out, sealed, failed };
}

/// The log's newest lines, colour codes and carriage-return redraws removed,
/// and every env value of four characters or more masked: a step's output
/// can print what it was given, and the log is stored unsealed.
export function readLog(text: string, secrets: string[] = []): string[] {
  const hidden = secrets.filter((v) => v.length >= 4).sort((a, b) => b.length - a.length);
  const mask = (l: string) => hidden.reduce((line, v) => line.split(v).join("••••"), l);
  return text
    .replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "")
    .split("\n")
    .map((l) => (l.includes("\r") ? (l.split("\r").filter(Boolean).pop() ?? "") : l).slice(0, LINE_MAX))
    .slice(-LOG_LINES - 1)
    .filter((l, i, all) => i < all.length - 1 || l !== "")
    .slice(-LOG_LINES)
    .map(mask);
}

type BuildRow = {
  id: string;
  projectId: string;
  status: string;
  steps: Step[];
  log: string[];
  providerMachineId: string | null;
  startedAt: Date;
  startedBy: string | null;
};
/// The one connection a build is moved on through, the one holding its lock:
/// queries through the pool beside it could wait on a pool that lock holders
/// have drained.
type Db = Pick<PoolClient, "query">;
type ProjectRow = Setup & { id: string; organizationId: string; slug: string; env: string | null; updatedAt: Date; builtAt: Date | null };

const envBound = (orgId: string, slug: string) => `cloud-env:${orgId}:${slug}`;

async function load(db: Db, buildId: string) {
  const b = await db.query<BuildRow>(
    `select id, "projectId", status, steps, log, "providerMachineId", "startedAt", "startedBy" from cloud_base_build where id = $1`,
    [buildId],
  );
  const build = b.rows[0];
  if (!build) return null;
  const p = await db.query<ProjectRow>(
    `select id, "organizationId", slug, branch, runtime, install, apps, env, "updatedAt", "builtAt" from cloud_project where id = $1`,
    [build.projectId],
  );
  return p.rows[0] ? { build, project: p.rows[0] } : null;
}

/// Writes to a build still in flight; false where it has ended meanwhile.
async function save(db: Db, id: string, fields: Partial<Pick<BuildRow, "steps" | "log" | "providerMachineId">>): Promise<boolean> {
  const { rowCount } = await db.query(
    `update cloud_base_build set steps = coalesce($2, steps), log = coalesce($3, log),
       "providerMachineId" = coalesce($4, "providerMachineId")
      where id = $1 and status = 'building'`,
    [id, fields.steps ? JSON.stringify(fields.steps) : null, fields.log ? JSON.stringify(fields.log) : null, fields.providerMachineId ?? null],
  );
  return rowCount === 1;
}

/// Ends a build as failed: the step that was running is marked so, `reason`
/// joins the log, the project shows Failed and the machine goes.
async function fail(db: Db, provider: Provider, build: BuildRow, project: ProjectRow, reason: string | null, steps = build.steps, log = build.log) {
  // The step it failed on: one the script marked, else the one running, else the next.
  const at = steps.some((s) => s.state === "failed")
    ? -1
    : steps.findIndex((s) => s.state === "running") === -1
      ? steps.findIndex((s) => s.state === "waiting")
      : steps.findIndex((s) => s.state === "running");
  const marked = steps.map((s, i) => (i === at ? { ...s, state: "failed" as const } : s));
  const lines = reason ? [...log, reason].slice(-LOG_LINES) : log;
  const { rowCount } = await db.query(
    `update cloud_base_build set status = 'failed', steps = $2, log = $3, "endedAt" = now() where id = $1 and status = 'building'`,
    [build.id, JSON.stringify(marked), JSON.stringify(lines)],
  );
  if (rowCount) await db.query(`update cloud_project set status = 'failed' where id = $1 and status = 'building'`, [project.id]);
  await closeBuildRun(db, build.id);
  await drop(provider, build.providerMachineId);
}

/// Deletes a build's machine. A base needs nothing of it once saved or
/// abandoned, and a plan may count a stopped machine against its limit.
export async function drop(provider: Provider, machineId: string | null) {
  if (!machineId) return;
  const m = await provider.get(machineId).catch(() => null);
  if (m) await provider.delete(m).catch((e) => console.error(`base build: deleting ${machineId}`, e));
}

/// A read-only token on the repo, or null where the Dray GitHub App isn't set
/// up here and the repo must be public. The same rule a task's machine is
/// held to: the repo's owner is one of the org's GitHub accounts and the
/// build's starter can push to it, or the app's reach would clone any repo
/// for anyone. Throws, worded for the reader, otherwise. Notes the repo's
/// GitHub id on the project the first time, which outlives a rename.
async function cloneToken(db: Db, project: ProjectRow, startedBy: string | null): Promise<string | null> {
  if (!appConfigured()) return null;
  const refused = (message: string) => new ProviderError(409, "not_installed", message);
  const owner = project.slug.split("/")[0];
  const { rowCount } = await db.query(`select 1 from org_github_account where "organizationId" = $1 and lower(login) = $2`, [
    project.organizationId,
    owner.toLowerCase(),
  ]);
  if (!rowCount) throw refused(`${owner} isn't one of this organization's GitHub accounts on Dray.`);
  if (!startedBy) throw refused("The person who started this build has left Dray.");
  const access = await pushAccess(startedBy, project.slug).catch((e) => {
    throw e instanceof RepoRefused ? refused(e.message) : e;
  });
  const minted = await mintToken(access.installation, { id: access.repo.id }, { contents: "read", metadata: "read" });
  await db.query(`update cloud_project set "repoId" = $2 where id = $1 and "repoId" is null`, [project.id, access.repo.id]);
  return minted.token;
}

const openEnv = (project: ProjectRow): Record<string, string> =>
  project.env ? JSON.parse(open(project.env, envBound(project.organizationId, project.slug))) : {};

/// Writes the script and its secrets and starts it, detached. Safe to repeat:
/// the script runs once whatever starts it.
async function launch(db: Db, provider: Provider, m: Machine, project: ProjectRow, startedBy: string | null) {
  const exec = provider.exec!;
  const env = openEnv(project);
  const token = await cloneToken(db, project, startedBy);
  const put = async (name: string, content: string) => {
    const res = await exec(m, ["sh", "-c", `mkdir -p ${DIR} && umask 077 && cat > ${DIR}/$1`, "sh", name], { stdin: content });
    if (res.exitCode !== 0) throw new Error(`writing ${name}: ${res.stderr.trim()}`);
  };
  await put("run.sh", buildScript(project.slug, project));
  const helper = imageHelper();
  if (helper) await put("dray-cloud", `${helper}\n`);
  else console.error("cloud-image.sh did not ship: the base keeps its image's dray-cloud helper.");
  await put("secrets", secrets(env, token));
  // Backgrounded on its own line: a backgrounded list would read no stdin.
  const res = await exec(m, ["sh", "-c", `nohup bash ${DIR}/run.sh >/dev/null 2>&1 </dev/null &`]);
  if (res.exitCode !== 0) throw new Error(`starting the build: ${res.stderr.trim()}`);
}

const SEP = "\n--dray-base--\n";
/// The log's last line once the disk is sealed, which is also how a later
/// call knows the machine is on its way to the snapshot.
const SAVING = "Saving the snapshot";

/// Moves one build on by whatever its machine has done since the last call,
/// and answers whether it is still building. Calls for one build never
/// overlap: a second waits for nothing and answers true.
export async function advanceBuild(provider: Provider, buildId: string): Promise<boolean> {
  const client = await pool.connect();
  let locked = false;
  try {
    locked = (await client.query<{ ok: boolean }>(`select pg_try_advisory_lock(hashtext($1)) as ok`, [`base:${buildId}`])).rows[0].ok;
    if (!locked) return true;
    return await step(client, provider, buildId);
  } finally {
    if (locked) await client.query(`select pg_advisory_unlock(hashtext($1))`, [`base:${buildId}`]).catch(() => {});
    client.release();
  }
}

async function step(db: Db, provider: Provider, buildId: string): Promise<boolean> {
  const found = await load(db, buildId);
  if (!found || found.build.status !== "building") return false;
  const { build, project } = found;
  await seenBuild(db, build.id);
  const failWith =(reason: string | null, steps?: Step[], log?: string[]) =>
    fail(db, provider, build, project, reason, steps, log).then(() => false);

  if (!provider.exec || !provider.stop) return failWith(`${provider.name} can't run a base build.`);
  if (Date.now() - build.startedAt.getTime() > TIMEOUT_MS) return failWith("Timed out after 90 minutes.");

  if (!build.providerMachineId) {
    let m: Machine;
    try {
      m = await provider.create([], `base-${build.id}`);
    } catch (e) {
      return failWith(`Couldn't start a machine: ${e instanceof Error ? e.message : e}`);
    }
    const steps = build.steps.map((s, i) => (i === 0 ? { ...s, state: "running" as const } : s));
    // Canceled while the machine was being made: nothing else would delete it.
    if (!(await save(db, build.id, { providerMachineId: m.id, steps }))) {
      await drop(provider, m.id);
      return false;
    }
    return true;
  }

  const m = await provider.get(build.providerMachineId);
  if (!m) return failWith("The build machine is gone.");
  if (m.state === "error") return failWith("The build machine failed.");
  const snapshotAt = build.steps.length - 1;

  if (build.steps[0].state !== "done") {
    if (m.state !== "running") return true;
    const at = Date.now();
    try {
      await launch(db, provider, m, project, build.startedBy);
    } catch (e) {
      // Refused by GitHub: the clone is what failed, not the machine.
      const cloning = e instanceof ProviderError && e.code === "not_installed";
      const steps = cloning ? build.steps.map((s, i) => ({ ...s, state: i === 0 ? ("done" as const) : i === 1 ? ("running" as const) : s.state })) : undefined;
      return failWith(e instanceof Error ? e.message : String(e), steps);
    }
    const ms = at - build.startedAt.getTime();
    await save(db, build.id, { steps: build.steps.map((s, i) => (i === 0 ? { ...s, state: "done", ms } : s)) });
    return true;
  }

  // Sealed and on its way to a snapshot: the machine is stopped first, since
  // a stopped disk saves at once and whole, and a suspended one not at all.
  if (build.steps[snapshotAt].state === "running" && build.log.at(-1) === SAVING) {
    if (m.state === "running") {
      await provider.stop!(m);
      return true;
    }
    if (m.state !== "stopped") return true;
    return finish(db, provider, build, project, m);
  }

  if (m.state !== "running") return true;
  const read = await provider.exec(m, ["sh", "-c", `cat ${DIR}/progress 2>/dev/null; printf '${SEP.replace(/\n/g, "\\n")}'; tail -n ${LOG_LINES} ${DIR}/log 2>/dev/null`]);
  const [progress = "", logText = ""] = read.stdout.split(SEP);
  const { steps, sealed, failed } = readProgress(build.steps, progress);
  const log = readLog(logText, Object.values(openEnv(project)));
  if (failed) return failWith(null, steps, log);
  if (!sealed) {
    await save(db, build.id, { steps, log });
    return true;
  }
  await provider.exec(m, ["rm", "-rf", DIR]);
  steps[snapshotAt] = { ...steps[snapshotAt], state: "running" };
  await save(db, build.id, { steps, log: [...log, SAVING].slice(-LOG_LINES) });
  // The machine's work is done: saving its disk is the provider's, and unbilled.
  await closeBuildRun(db, build.id);
  await provider.stop(m);
  return true;
}

/// Saves the stopped machine as the project's base and ends the build.
async function finish(db: Db, provider: Provider, build: BuildRow, project: ProjectRow, m: Machine): Promise<boolean> {
  const name = `base-${project.id.slice(0, 8)}-${build.id.slice(0, 8)}`;
  let snap;
  try {
    // Asked for once: a later call finds it by name and waits for it.
    snap = (await provider.savedSnapshot?.(name)) ?? (await provider.snapshot(m, name));
  } catch (e) {
    return fail(db, provider, build, project, `Couldn't save the snapshot: ${e instanceof Error ? e.message : e}`).then(() => false);
  }
  if (snap.state === "failed") return fail(db, provider, build, project, `Couldn't save the snapshot: ${snap.error ?? "failed"}`).then(() => false);
  // The machine stays until its disk is saved.
  if (snap.state === "saving" && provider.savedSnapshot) return true;
  const at = build.steps.length - 1;
  const from = build.startedAt.getTime() + build.steps.slice(0, at).reduce((n, s) => n + (s.ms ?? 0), 0);
  const steps = build.steps.map((s, i) => (i === at ? { ...s, state: "done" as const, ms: Math.max(0, Date.now() - from) } : s));
  const log = build.log;
  const { rowCount } = await db.query(
    `update cloud_base_build set status = 'ready', steps = $2, log = $3, snapshot = $4, "endedAt" = now()
      where id = $1 and status = 'building'`,
    [build.id, JSON.stringify(steps), JSON.stringify(log), snap.name],
  );
  if (rowCount) {
    // A setup saved after this build started is not what the base holds.
    await db.query(
      `update cloud_project set snapshot = $2, "builtAt" = now(),
         status = case when "updatedAt" > $3 then 'out_of_date' else 'ready' end
       where id = $1`,
      [project.id, snap.name, build.startedAt],
    );
  }
  await drop(provider, m.id);
  return false;
}
