-- Dray Cloud's base tables (#1810): what `pnpm db:migrate` runs for the Cloud
-- account tables, the env audit, `machine_run` and `server.os`/`taskCount` in
-- src/lib/schema.ts, made with `auth generate` against a database at main's
-- schema. Kept to review; db:migrate stays the way to apply it.

alter table "server" add column "os" text;

alter table "server" add column "taskCount" integer;

create table "cloud_plan" ("id" text not null primary key, "organizationId" text not null unique references "organization" ("id") on delete cascade, "plan" text not null, "priceCents" integer not null, "includedCents" integer not null, "centsPerHour" integer not null, "periodStart" timestamptz not null, "periodEnd" timestamptz not null, "status" text not null, "createdAt" timestamptz default CURRENT_TIMESTAMP not null, "updatedAt" timestamptz default CURRENT_TIMESTAMP not null);

create table "cloud_credit" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "amountCents" integer not null, "reason" text not null, "createdAt" timestamptz default CURRENT_TIMESTAMP not null);

create table "cloud_usage_day" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "day" text not null, "seconds" integer not null, "cents" integer not null);

create table "github_installation" ("id" text not null primary key, "githubAccountId" bigint not null unique, "login" text not null, "installationId" bigint not null unique, "createdAt" timestamptz default CURRENT_TIMESTAMP not null, "updatedAt" timestamptz default CURRENT_TIMESTAMP not null);

create table "org_github_account" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "githubAccountId" bigint not null, "login" text not null, "verifiedBy" text references "user" ("id") on delete set null, "verifiedAt" timestamptz default CURRENT_TIMESTAMP not null, "createdAt" timestamptz default CURRENT_TIMESTAMP not null);

create table "cloud_project" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "repoId" bigint, "slug" text not null, "branch" text not null, "status" text not null, "runtime" text not null, "install" text not null, "workspace" text, "apps" jsonb not null, "env" text, "envNames" jsonb not null, "snapshot" text, "builtAt" timestamptz, "createdBy" text references "user" ("id") on delete set null, "createdAt" timestamptz default CURRENT_TIMESTAMP not null, "updatedAt" timestamptz default CURRENT_TIMESTAMP not null);

create table "machine_run" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "userId" text references "user" ("id") on delete set null, "machineId" text not null, "size" text not null, "task" text, "startedAt" timestamptz default CURRENT_TIMESTAMP not null, "endedAt" timestamptz, "perHourCents" integer not null);

create table "cloud_base_build" ("id" text not null primary key, "projectId" text not null references "cloud_project" ("id") on delete cascade, "status" text not null, "steps" jsonb not null, "log" jsonb not null, "providerMachineId" text, "startedBy" text references "user" ("id") on delete set null, "startedAt" timestamptz default CURRENT_TIMESTAMP not null, "endedAt" timestamptz);

create index "cloud_credit_organizationId_idx" on "cloud_credit" ("organizationId");

create index "cloud_usage_day_organizationId_idx" on "cloud_usage_day" ("organizationId");

create index "org_github_account_organizationId_idx" on "org_github_account" ("organizationId");

create index "org_github_account_githubAccountId_idx" on "org_github_account" ("githubAccountId");

create index "cloud_project_organizationId_idx" on "cloud_project" ("organizationId");

create index "machine_run_organizationId_idx" on "machine_run" ("organizationId");

create index "machine_run_machineId_idx" on "machine_run" ("machineId");

create index "cloud_base_build_projectId_idx" on "cloud_base_build" ("projectId");

create unique index "cloud_usage_day_organizationId_day_uidx" on "cloud_usage_day" ("organizationId", "day");

create unique index "org_github_account_organizationId_githubAccountId_uidx" on "org_github_account" ("organizationId", "githubAccountId");

create unique index "cloud_project_organizationId_slug_uidx" on "cloud_project" ("organizationId", "slug");

create table "cloud_env_audit" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete cascade, "projectId" text references "cloud_project" ("id") on delete set null, "slug" text not null, "userId" text references "user" ("id") on delete set null, "actor" text not null, "action" text not null, "names" jsonb not null, "createdAt" timestamptz default CURRENT_TIMESTAMP not null);

create index "cloud_env_audit_organizationId_idx" on "cloud_env_audit" ("organizationId");

-- By hand, after db:migrate, on a database migrated from 046cfa45 (Postgres-dev),
-- where `org_github_account` kept the app's install per org. db:migrate adds
-- `github_installation`, `verifiedBy` and `verifiedAt` but never moves or drops
-- a column, so this moves each owner's install over once and drops the copy.
-- Rows linked before this were never proved: their `verifiedBy` stays null.
-- Does nothing on a database that never had the column.
do $$
begin
  if exists (select 1 from information_schema.columns where table_name = 'org_github_account' and column_name = 'installationId') then
    insert into "github_installation" ("id", "githubAccountId", "login", "installationId")
      select distinct on ("githubAccountId") gen_random_uuid()::text, "githubAccountId", "login", "installationId"
        from "org_github_account" where "installationId" is not null
       order by "githubAccountId", "createdAt" desc
    on conflict do nothing;
    alter table "org_github_account" drop column "installationId";
  end if;
end $$;

-- By hand, on Postgres-dev: an earlier schema here named the build's machine
-- `machineId`, which db:migrate re-added beside `providerMachineId`. It is
-- empty there; drop it once `providerMachineId` exists.
do $$
begin
  if exists (select 1 from information_schema.columns where table_name = 'cloud_base_build' and column_name = 'providerMachineId')
     and exists (select 1 from information_schema.columns where table_name = 'cloud_base_build' and column_name = 'machineId') then
    alter table "cloud_base_build" drop column "machineId";
  end if;
end $$;
