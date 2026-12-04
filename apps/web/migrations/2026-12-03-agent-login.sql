-- Cloud agent logins (#1810): what `pnpm db:migrate` runs for the
-- `agentLogin` table in src/lib/schema.ts, made with `auth generate`
-- against a scratch database. Kept to review; db:migrate stays the way to apply it.

create table "agent_login" ("id" text not null primary key, "userId" text not null references "user" ("id") on delete cascade, "agent" text not null, "secret" text not null, "hint" text, "expiresAt" timestamptz, "createdAt" timestamptz default CURRENT_TIMESTAMP not null, "updatedAt" timestamptz default CURRENT_TIMESTAMP not null);

create unique index "agent_login_userId_agent_uidx" on "agent_login" ("userId", "agent");