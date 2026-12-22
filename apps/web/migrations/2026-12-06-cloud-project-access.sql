-- A project's sensitive env names and who last changed its setup (#1856).
-- What `db:migrate` adds for these two fields, recorded here. Run before the
-- deploy that reads them; older code is untouched by it. Repeatable.

alter table "cloud_project" add column if not exists "envSensitive" jsonb;
alter table "cloud_project" add column if not exists "changedBy" text references "user" ("id") on delete set null;
