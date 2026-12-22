-- A paused bot's routine wakes its Cloud machine (#1820): the heartbeat
-- keeps the bot's next routine time in `cloud_machine."wakeAt"`, and the
-- minute cron at /api/cloud/wake resumes a paused bot's machine just before
-- it. What db:migrate runs for the field in src/lib/schema.ts. Safe to run
-- again.

alter table "cloud_machine" add column if not exists "wakeAt" timestamptz;
