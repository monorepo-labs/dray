-- Cloud for bots (#1862): agents sign in on the machine itself, so the site
-- keeps no agent login. `agent_login` was never written in production.
-- `pnpm db:migrate` never drops a table, so this is by hand, after the deploy
-- that stops reading it.

drop table if exists "agent_login";
