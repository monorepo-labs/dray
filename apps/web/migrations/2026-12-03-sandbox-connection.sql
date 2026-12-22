-- Bring-your-own sandbox (#1798): what `pnpm db:migrate` runs for the
-- `sandboxConnection` table in src/lib/schema.ts, made with `auth generate`
-- against a scratch database. Kept to review; db:migrate stays the way to apply it.

create table "sandbox_connection" ("id" text not null primary key, "userId" text not null references "user" ("id") on delete cascade, "provider" text not null, "method" text not null, "secret" text not null, "hint" text, "account" text, "org" text, "scope" text, "accessExpiresAt" timestamptz, "checkedAt" timestamptz, "lastError" text, "createdAt" timestamptz default CURRENT_TIMESTAMP not null, "updatedAt" timestamptz default CURRENT_TIMESTAMP not null);

create unique index "sandbox_connection_userId_provider_uidx" on "sandbox_connection" ("userId", "provider");