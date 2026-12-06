-- The Cloud log says where each act came from, and holds setup changes and
-- build starts beside env's (#1856). What `db:migrate` adds for the new
-- fields, plus the index the log is read by. Run before the deploy that
-- writes them; older code is untouched by it. Repeatable.

alter table "cloud_env_audit" add column if not exists "app" text;
alter table "cloud_env_audit" add column if not exists "machine" text;
alter table "cloud_env_audit" add column if not exists "ip" text;
alter table "cloud_env_audit" add column if not exists "location" text;
alter table "cloud_env_audit" add column if not exists "detail" jsonb;
create index if not exists "cloud_env_audit_org_createdAt_idx" on "cloud_env_audit" ("organizationId", "createdAt" desc);
