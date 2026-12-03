-- Dray Cloud payments through Dodo (#1814): what `pnpm db:migrate` runs for
-- the billing columns on `cloud_plan` and `cloud_credit` and the `billing_event`
-- table in src/lib/schema.ts, made with `auth generate` against a database at
-- the schema before it. Kept to review; db:migrate stays the way to apply it.

alter table "cloud_plan" add column "dodoCustomerId" text;

alter table "cloud_plan" add column "dodoSubscriptionId" text;

alter table "cloud_plan" add column "cancelAtPeriodEnd" boolean default false;

alter table "cloud_plan" add column "nextPlan" text;

alter table "cloud_credit" add column "paymentId" text;

create table "billing_event" ("id" text not null primary key, "type" text not null, "receivedAt" timestamptz default CURRENT_TIMESTAMP not null);

create unique index "cloud_plan_dodoCustomerId_uidx" on "cloud_plan" ("dodoCustomerId");

create unique index "cloud_plan_dodoSubscriptionId_uidx" on "cloud_plan" ("dodoSubscriptionId");

create unique index "cloud_credit_paymentId_uidx" on "cloud_credit" ("paymentId");
