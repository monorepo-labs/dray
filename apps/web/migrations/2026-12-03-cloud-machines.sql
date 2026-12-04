-- Dray Cloud machines and metering (#1820): `cloud_machine`, `machine_run`
-- as the one record of usage, and the foreign keys `pnpm db:migrate` can't
-- change on a table that already exists. Names match what db:migrate makes on
-- a fresh database. Safe to run again, before or after db:migrate, on a
-- database holding #1812's Cloud tables with or without the first
-- `cloud_machine`. Fails on purpose if `machine_run` holds a row whose
-- `machineId` names no `cloud_machine`: delete those first (dev only).

begin;

create table if not exists "cloud_machine" (
  "id" text not null primary key,
  "organizationId" text not null references "organization" ("id") on delete restrict,
  "userId" text references "user" ("id") on delete set null,
  "slug" text not null,
  "size" text not null,
  "state" text not null,
  "providerId" text,
  "archived" jsonb,
  "idleSince" timestamptz,
  "createdAt" timestamptz default CURRENT_TIMESTAMP not null,
  "updatedAt" timestamptz default CURRENT_TIMESTAMP not null
);

-- The first cut cascaded both and required a user.
alter table "cloud_machine" alter column "userId" drop not null;
alter table "cloud_machine" drop constraint if exists "cloud_machine_organizationId_fkey",
  add constraint "cloud_machine_organizationId_fkey" foreign key ("organizationId") references "organization" ("id") on delete restrict;
alter table "cloud_machine" drop constraint if exists "cloud_machine_userId_fkey",
  add constraint "cloud_machine_userId_fkey" foreign key ("userId") references "user" ("id") on delete set null;

create index if not exists "cloud_machine_organizationId_idx" on "cloud_machine" ("organizationId");
create index if not exists "cloud_machine_userId_idx" on "cloud_machine" ("userId");
drop index if exists "cloud_machine_providerId_idx";
alter table "cloud_machine" drop constraint if exists "cloud_machine_providerId_key",
  add constraint "cloud_machine_providerId_key" unique ("providerId");

alter table "machine_run" add column if not exists "lastSeenAt" timestamptz;
alter table "machine_run" drop constraint if exists "machine_run_organizationId_fkey",
  add constraint "machine_run_organizationId_fkey" foreign key ("organizationId") references "organization" ("id") on delete restrict;
alter table "machine_run" drop constraint if exists "machine_run_machineId_fkey",
  add constraint "machine_run_machineId_fkey" foreign key ("machineId") references "cloud_machine" ("id") on delete restrict;
create index if not exists "machine_run_organizationId_startedAt_idx" on "machine_run" ("organizationId", "startedAt");
-- One open run per machine, so a wake can never bill twice. db:migrate has no
-- partial index, so this lives here alone.
create unique index if not exists "machine_run_machineId_open_uidx" on "machine_run" ("machineId") where "endedAt" is null;

-- Usage is read off machine_run; the day table was never written.
drop table if exists "cloud_usage_day";

commit;
