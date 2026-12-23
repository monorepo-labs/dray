-- What 2026-12-23-mcp.sql stands on, for a database that has neither:
-- `jwks`, the keys permits are signed with, and `mcp_sign_in`, unused but in
-- the schema. Production has both. Run this first where they are missing.
--
-- Undo, after the undo in 2026-12-23-mcp.sql:
--   drop table mcp_sign_in, jwks;

begin;

create table "jwks" ("id" text not null primary key, "publicKey" text not null, "privateKey" text not null, "createdAt" timestamptz not null, "expiresAt" timestamptz, "alg" text, "crv" text);

create table "mcp_sign_in" ("id" text not null primary key, "serverId" text not null references "server" ("id") on delete cascade, "returnUrl" text not null, "state" text not null, "client" text not null, "redirectHost" text not null, "expiresAt" timestamptz not null);

commit;
