-- `jwks`, the keys permits are signed with, as production has it. Run it
-- before 2026-12-23-mcp.sql on a database without the table.
--
-- Undo, after the undo in 2026-12-23-mcp.sql:
--   drop table jwks;

begin;

create table "jwks" ("id" text not null primary key, "publicKey" text not null, "privateKey" text not null, "createdAt" timestamptz not null, "expiresAt" timestamptz, "alg" text, "crv" text);

commit;
