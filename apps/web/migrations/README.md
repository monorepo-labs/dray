# Migrations

`pnpm db:migrate` adds tables and columns from `src/lib/schema.ts` but never renames, drops, backfills, changes a foreign key or makes a partial index. These files record what it runs and hold the hand SQL it can't. Apply with `psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f <file>`.

## Dray Cloud (#1810, #1814, #1819, #1820), in this order

On a database at `main`'s schema before Cloud (production), run each file, then `pnpm db:migrate`, which then finds nothing left to do:

1. `2026-12-03-cloud-base.sql`: Cloud account tables, env audit, `machine_run`, `server.os`/`taskCount`. Its two hand steps at the end do nothing on a fresh database.
2. `2026-12-03-agent-login.sql`: `agent_login`.
3. `2026-12-03-cloud-billing.sql`: Dodo columns and `billing_event`.
4. `2026-12-03-cloud-billing-review.sql`: `cloud_period`, money FKs to restrict, `cloud_credit.kind`/`note` in place of `reason`, no `cloud_plan.centsPerHour`. One transaction.
5. `2026-12-03-cloud-base-build.sql`: `providerMachineId`, `snapshot`, one build in flight per project.
6. `2026-12-03-cloud-machines.sql`: `cloud_machine`, `machine_run`'s FKs and open-run index, drops `cloud_usage_day`. One transaction.
7. `2026-12-04-cloud-machine-kind.sql`: `cloud_machine.kind`, `task` or `bot`, defaulting to `task`.
8. `2026-12-04-cloud-machine-wake-at.sql`: `cloud_machine."wakeAt"`, when a paused bot's routine wakes its machine.

9. `2026-12-04-machine-run-build.sql` (#1851): `machine_run."buildId"` and a nullable `machineId`, so a base build is a run too. Run it before the deploy that meters builds; older code is untouched by it.
10. `2026-12-06-cloud-project-access.sql` (#1856): `cloud_project."envSensitive"` and `"changedBy"`. Run it, or `pnpm db:migrate`, before the deploy that reads them.
11. `2026-12-06-cloud-audit-source.sql` (#1856): `cloud_env_audit`'s `app`, `machine`, `ip`, `location` and `detail`, and the index its log is read by. Before the deploy that writes them.
12. `2026-12-06-drop-agent-login.sql` (#1862): drops `agent_login`, which nothing reads any more. **After** the deploy that stops reading it, unlike the rest. Skip step 2 on a database that never had it.

`2026-12-03-sandbox-connection.sql` came before all of these and is already applied where `main` is.

## Remote MCP (#874)

1. `2026-12-23-jwks.sql`: `jwks`, only where a database lacks it, and before any deploy of the code that lists it. Production has it.
2. `2026-12-23-mcp.sql`: the sign-in tables for assistants and `connection_server`. Nine new tables, none altered. Before the deploy that sets `MCP_ORIGIN`; its header holds the undo.

Both are on dev since 2026-12-23. Production waits for the second. Its `mcp_sign_in` is left from before, and nothing reads it.
