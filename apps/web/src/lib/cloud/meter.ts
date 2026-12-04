import type { PoolClient } from "pg";
import { pool } from "../db.ts";
import { allows, DEFAULT_MACHINE, MACHINES, type MachineId, machineById, planById, TRIAL_TASKS } from "../plans.ts";
import { ProviderError, type Spec } from "./provider.ts";

/// Dray Cloud's meter. `machine_run` is the one record: a run per awake
/// period at its size's rate, and every usage figure is read off it. An open
/// run counts to its machine's last heartbeat, not to now, so a machine that
/// went quiet stops costing. Sleeping is never a run. Spend comes out of a
/// paid plan's included amount, then the org's credit; debiting a closed
/// period's overage is the billing side's.

export type Size = MachineId;

export const isSize = (v: unknown): v is Size => typeof v === "string" && !!machineById(v);

function machine(size: Size) {
  const m = machineById(size);
  if (!m) throw new Error(`lib/plans.ts has no ${size} machine`);
  return m;
}

export const specOf = (size: Size): Spec => ({ vcpus: machine(size).vcpu, memMiB: machine(size).memoryGb * 1024 });
/// Whole cents an hour, since `perHourCents` is an integer.
export const centsPerHour = (size: Size) => Math.round(machine(size).perHour * 100);

const num = (v: unknown) => (v === null || v === undefined ? 0 : Number(v));
const DAY = 86_400_000;
/// How long past its last heartbeat an open run still counts: a beat is a
/// minute apart, so this covers a few missed ones and no more.
export const GRACE = 5 * 60_000;

export type Run = { startedAt: Date; endedAt: Date | null; lastSeenAt: Date | null; perHourCents: number };

/// Where a run stops counting: its end, or for an open one its last sign of
/// life plus [`GRACE`], never past `now`.
export const runEnd = (r: Run, now: number) =>
  r.endedAt?.getTime() ?? Math.min(now, (r.lastSeenAt ?? r.startedAt).getTime() + GRACE);

/// Seconds and cents of `runs` inside `[from, to)`.
export function spent(runs: Run[], from: number, to: number, now: number) {
  let seconds = 0;
  let cents = 0;
  for (const r of runs) {
    const s = Math.max(r.startedAt.getTime(), from);
    const e = Math.min(runEnd(r, now), to);
    if (e <= s) continue;
    seconds += (e - s) / 1000;
    cents += ((e - s) / 3_600_000) * num(r.perHourCents);
  }
  return { seconds, cents };
}

/// Each UTC day's seconds and cents inside `[from, to)`, for the plan's chart.
export function days(runs: Run[], from: number, to: number, now: number) {
  const out: { day: string; seconds: number; cents: number }[] = [];
  for (let d = Math.floor(from / DAY) * DAY; d < Math.min(to, now); d += DAY) {
    const { seconds, cents } = spent(runs, Math.max(d, from), Math.min(d + DAY, to), now);
    if (seconds > 0) out.push({ day: new Date(d).toISOString().slice(0, 10), seconds: Math.round(seconds), cents: Math.round(cents) });
  }
  return out;
}

const RUN = `"startedAt", "endedAt", "lastSeenAt", "perHourCents"`;

/// The org's runs that touch `[from, to)`.
export async function runsIn(q: Pick<PoolClient, "query">, orgId: string, from: Date, to: Date): Promise<Run[]> {
  const { rows } = await q.query<Run>(
    `select ${RUN} from machine_run where "organizationId" = $1 and "startedAt" < $3 and ("endedAt" is null or "endedAt" > $2)`,
    [orgId, from, to],
  );
  return rows;
}

type PlanRow = { plan: string; priceCents: number; includedCents: number; periodStart: Date; periodEnd: Date; status: string };

/// A plan someone pays for: a row naming a priced plan that isn't canceled.
/// A Free row is no plan. Never gate on a row existing.
export const paidPlan = (p: PlanRow | null | undefined): p is PlanRow =>
  !!p && p.status !== "canceled" && (planOfRow(p)?.price ?? 0) > 0;

const planOfRow = (p: PlanRow) => planById(p.plan.toLowerCase());

/// The period spend is read over: a paid plan's, else the calendar month.
export function periodOf(plan: PlanRow | null, now = Date.now()) {
  if (paidPlan(plan)) return { from: plan.periodStart, to: plan.periodEnd };
  const d = new Date(now);
  return { from: new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1)), to: new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 1)) };
}

export async function planOf(q: Pick<PoolClient, "query">, orgId: string): Promise<PlanRow | null> {
  const { rows } = await q.query<PlanRow>(`select * from cloud_plan where "organizationId" = $1`, [orgId]);
  return rows[0] ?? null;
}

/// Runs `work` in a transaction holding the org's lock, so two starts can't
/// both pass the cap.
async function locked<T>(orgId: string, work: (q: PoolClient) => Promise<T>): Promise<T> {
  const client = await pool.connect();
  try {
    await client.query("begin");
    await client.query("select pg_advisory_xact_lock(hashtext($1))", [`cloud-org:${orgId}`]);
    const out = await work(client);
    await client.query("commit");
    return out;
  } catch (e) {
    await client.query("rollback").catch(() => {});
    throw e;
  } finally {
    client.release();
  }
}

/// The sizes an org may start: its paid plan's, or up to the default size on
/// credit alone. `offered` is what the provider can make, null for anything.
export function sizesFor(plan: PlanRow | null, offered: Spec[] | null = null) {
  const def = DEFAULT_MACHINE;
  return MACHINES.map((m) => {
    const inPlan = paidPlan(plan) ? allows(planOfRow(plan)!, m) : m.vcpu <= def.vcpu && m.memoryGb <= def.memoryGb;
    const spec = specOf(m.id);
    const made = !offered || offered.some((o) => o.vcpus === spec.vcpus && o.memMiB === spec.memMiB);
    return { id: m.id, name: m.name, vcpu: m.vcpu, memoryGb: m.memoryGb, allowed: inPlan && made };
  });
}

/// What the org has left this period, in cents: the paid plan's included
/// amount and the credit balance, less what its runs have cost so far.
async function leftIn(q: Pick<PoolClient, "query">, orgId: string, plan: PlanRow | null, now = Date.now()) {
  const { from, to } = periodOf(plan, now);
  const used = spent(await runsIn(q, orgId, from, to), from.getTime(), to.getTime(), now).cents;
  const balance = num((await q.query(`select sum("amountCents") as c from cloud_credit where "organizationId" = $1`, [orgId])).rows[0].c);
  return (paidPlan(plan) ? num(plan.includedCents) : 0) + balance - used;
}

/// Max concurrent cloud tasks: the paid plan's own (`tasksAwake`), or
/// `TRIAL_TASKS` on Free with the trial, plus one per $2 of credit bought in
/// the last 30 days. The trial's credit is not bought, so Free on bought
/// credit alone gets the $2 rule and nothing under it.
async function capIn(q: PoolClient, orgId: string, plan: PlanRow | null, now = Date.now()) {
  const since = new Date(now - 30 * DAY);
  const bought = num(
    (
      await q.query(
        `select sum("amountCents") as c from cloud_credit where "organizationId" = $1 and "amountCents" > 0 and kind <> 'trial' and "createdAt" >= $2`,
        [orgId, since],
      )
    ).rows[0].c,
  );
  const trial = async () =>
    !!(await q.query(`select 1 from cloud_credit where "organizationId" = $1 and kind = 'trial'`, [orgId])).rowCount;
  const base = paidPlan(plan) ? planOfRow(plan)!.tasksAwake : (await trial()) ? TRIAL_TASKS : 0;
  return base + Math.floor(bought / 200);
}

/// What a run is of: a task's or bot's machine, or one build of a project's
/// base, whose machine is no `cloud_machine`.
export type RunStart = { userId: string; size: Size; task: string | null } & ({ machineId: string } | { buildId: string });

/// The column a run is found by, and its id there.
const runOf = (run: { machineId: string } | { buildId: string }) =>
  "buildId" in run ? (['"buildId"', run.buildId] as const) : (['"machineId"', run.machineId] as const);

/// Opens a run for a machine about to wake, once the org's plan, spend and
/// cap allow it. Answers the run's id, and `opened` false where the machine
/// already had one open: only the caller that opened a run may cancel it, or
/// a failed wake would delete time another wake is billing. Refused with a
/// sentence for the reader: no paid plan and no credit, a size past the plan,
/// nothing left to spend, or its max concurrent cloud tasks reached.
export async function admit(orgId: string, run: RunStart): Promise<{ id: string; opened: boolean }> {
  return locked(orgId, async (q) => {
    const [column, of] = runOf(run);
    const open = await q.query<{ id: string }>(`select id from machine_run where ${column} = $1 and "endedAt" is null`, [of]);
    if (open.rows[0]) return { id: open.rows[0].id, opened: false };
    const plan = await planOf(q, orgId);
    const paid = paidPlan(plan);
    const left = await leftIn(q, orgId, plan);
    // With no paid plan, credit is what opens Cloud: the trial's or bought.
    if (!paid && left <= 0) throw new ProviderError(402, "no_plan", "This organization has no Cloud plan or credit.");
    if (!sizesFor(plan).find((s) => s.id === run.size)?.allowed) {
      const which = paid ? planOfRow(plan)!.name : "Cloud on credit";
      throw new ProviderError(403, "size_not_in_plan", `${which} doesn't include ${machine(run.size).name} machines.`);
    }
    if (left <= 0) throw new ProviderError(402, "no_usage_left", "This organization has used all its Cloud. Add credits on drayhq.com.");
    const cap = await capIn(q, orgId, plan);
    const awake = num((await q.query(`select count(*) as n from machine_run where "organizationId" = $1 and "endedAt" is null`, [orgId])).rows[0].n);
    if (awake >= cap) {
      throw new ProviderError(429, "machine_cap", `This organization is at its max concurrent cloud tasks (${cap}).`);
    }
    const id = crypto.randomUUID();
    await q.query(
      `insert into machine_run (id, "organizationId", "userId", ${column}, size, task, "startedAt", "lastSeenAt", "perHourCents")
       values ($1, $2, $3, $4, $5, $6, now(), now(), $7)`,
      [id, orgId, run.userId, of, run.size, run.task, centsPerHour(run.size)],
    );
    return { id, opened: true };
  });
}

/// Whether the org has nothing left to spend this period. Its awake machines
/// are paused on it, and `admit` refuses to wake them until it has again.
export async function spentOut(orgId: string): Promise<boolean> {
  return (await leftIn(pool, orgId, await planOf(pool, orgId))) <= 0;
}

/// A base build moved on: its open run counts on to now, as a heartbeat does
/// for a machine's. Takes the caller's connection, the one holding the
/// build's lock.
export async function seenBuild(q: Pick<PoolClient, "query">, buildId: string) {
  await q.query(`update machine_run set "lastSeenAt" = now() where "buildId" = $1 and "endedAt" is null`, [buildId]);
}

/// Ends a base build's run, however the build ended.
export async function closeBuildRun(q: Pick<PoolClient, "query">, buildId: string) {
  await q.query(`update machine_run set "endedAt" = greatest("startedAt", now()) where "buildId" = $1 and "endedAt" is null`, [buildId]);
}

/// Takes back a run whose machine never started, so it costs nothing.
export async function cancelRun(runId: string) {
  await pool.query(`delete from machine_run where id = $1`, [runId]);
}

/// A heartbeat: the machine's open run counts on to now.
export async function seen(machineId: string) {
  await pool.query(`update machine_run set "lastSeenAt" = now() where "machineId" = $1 and "endedAt" is null`, [machineId]);
}

/// Ends the machine's open run: now, or at its last heartbeat where the
/// machine stopped without saying so.
export async function closeRun(machineId: string, atLastSeen = false) {
  await pool.query(
    `update machine_run set "endedAt" = greatest("startedAt", ${atLastSeen ? `coalesce("lastSeenAt", "startedAt")` : "now()"})
      where "machineId" = $1 and "endedAt" is null`,
    [machineId],
  );
}
