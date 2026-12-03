-- Dray Cloud billing, after the schema review (#1814). Written by hand, since
-- `pnpm db:migrate` won't rename a column, change a foreign key, backfill, or
-- add a partial index. Run after 2026-12-03-cloud-billing.sql, with
-- `psql "$DATABASE_URL" -f`; db:migrate then finds nothing left to do.
-- One transaction: it applies whole or not at all.

begin;

-- 3. Billing periods, each closed once, with its usage debit keyed to it.
create table "cloud_period" ("id" text not null primary key, "organizationId" text not null references "organization" ("id") on delete restrict, "periodStart" timestamptz not null, "periodEnd" timestamptz not null, "plan" text not null, "includedCents" integer not null, "usedCents" integer, "closedAt" timestamptz);

create unique index "cloud_period_organizationId_periodStart_uidx" on "cloud_period" ("organizationId", "periodStart");

-- 1. An org's money records stop its delete instead of going with it.
alter table "cloud_plan" drop constraint "cloud_plan_organizationId_fkey",
  add constraint "cloud_plan_organizationId_fkey" foreign key ("organizationId") references "organization" ("id") on delete restrict;

alter table "cloud_credit" drop constraint "cloud_credit_organizationId_fkey",
  add constraint "cloud_credit_organizationId_fkey" foreign key ("organizationId") references "organization" ("id") on delete restrict;

-- 15. The plan's rate in millionths of a dollar an hour.
alter table "cloud_plan" rename column "centsPerHour" to "microsPerHour";

update "cloud_plan" set "microsPerHour" = "microsPerHour" * 10000;

-- 13. A credit's kind from a fixed set, with the old free text kept as a note.
alter table "cloud_credit" add column "kind" text, add column "note" text;

update "cloud_credit" set
  "kind" = case
    when "reason" in ('credits', 'top-up', 'topup') then 'topup'
    when "reason" = 'trial' then 'trial'
    when "reason" = 'refund' then 'refund'
    when "reason" = 'overage' or "reason" like 'usage%' then 'usage'
    when "reason" = 'grant' then 'grant'
    else 'adjustment'
  end,
  "note" = case when "reason" in ('credits', 'top-up', 'topup', 'trial', 'refund', 'grant') then null else "reason" end;

alter table "cloud_credit" alter column "kind" set not null, drop column "reason",
  add constraint "cloud_credit_kind_check" check ("kind" in ('topup', 'trial', 'usage', 'refund', 'grant', 'adjustment'));

-- 6, 10, 3. What a refund takes back from, who took a trial, which period a
-- usage debit closes.
alter table "cloud_credit" add column "refundOf" text,
  add column "userId" text references "user" ("id") on delete set null,
  add column "periodId" text references "cloud_period" ("id") on delete restrict;

create index "cloud_credit_refundOf_idx" on "cloud_credit" ("refundOf");

-- 10. One trial per org and one per user.
create unique index "cloud_credit_trial_org_uidx" on "cloud_credit" ("organizationId") where "kind" = 'trial';

create unique index "cloud_credit_trial_user_uidx" on "cloud_credit" ("userId") where "kind" = 'trial';

-- 3. One usage debit per period.
create unique index "cloud_credit_usage_period_uidx" on "cloud_credit" ("periodId") where "kind" = 'usage';

-- 20. Which org and Dodo object an event was about.
alter table "billing_event" add column "organizationId" text references "organization" ("id") on delete set null,
  add column "objectId" text;

create index "billing_event_organizationId_idx" on "billing_event" ("organizationId");

create index "billing_event_objectId_idx" on "billing_event" ("objectId");

commit;
