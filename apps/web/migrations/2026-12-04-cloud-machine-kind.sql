-- Bots on Dray Cloud (#1820): `cloud_machine.kind`, `task` or `bot`. A bot's
-- machine only ever pauses; a task's is snapshotted and deleted after a day
-- idle. What db:migrate runs for the field in src/lib/schema.ts, with the
-- default every existing row needs. Safe to run again.

alter table "cloud_machine" add column if not exists "kind" text not null default 'task';
-- db:migrate makes the column with no default; every writer names it, and
-- this keeps one that doesn't on `task`.
alter table "cloud_machine" alter column "kind" set default 'task';
