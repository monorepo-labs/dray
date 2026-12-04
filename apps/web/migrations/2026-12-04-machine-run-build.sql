-- A base build's machine is metered as a run (#1851). Its machine is no
-- `cloud_machine`, so the run names its build instead. `db:migrate` adds
-- `buildId` but can't drop a NOT NULL or make a partial index. Safe before the
-- deploy that needs it: older code always writes `machineId`. Repeatable.

begin;

alter table "machine_run" alter column "machineId" drop not null;
alter table "machine_run" add column if not exists "buildId" text;
create index if not exists "machine_run_buildId_idx" on "machine_run" ("buildId");
-- One open run per build, as `machine_run_machineId_open_uidx` is per machine.
create unique index if not exists "machine_run_buildId_open_uidx" on "machine_run" ("buildId") where "endedAt" is null;

commit;
