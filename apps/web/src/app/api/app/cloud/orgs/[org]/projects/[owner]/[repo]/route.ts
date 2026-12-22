import { project, saveProject } from "@/lib/cloud/account";
import { buildProvider } from "@/lib/cloud/routes";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// A project's base setup and its newest build. Env comes as names alone.
export const GET = accountRoute((_req, userId, { org, slug }) => project(userId, org, slug, buildProvider()));

/// Saves the setup: `{branch, runtime, install, workspace, apps, env}`, where
/// an env entry with a null value keeps the one saved under its name.
export const PUT = accountRoute(async (req, userId, { org, slug, via }) =>
  saveProject(userId, org, slug, await req.json().catch(() => null), via),
);
