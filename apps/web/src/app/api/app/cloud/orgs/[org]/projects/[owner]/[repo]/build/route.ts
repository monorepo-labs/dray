import { after } from "next/server";
import { advanceBuild } from "@/lib/cloud/base-build";
import { cancelBuild, startBuild } from "@/lib/cloud/account";
import { accountRoute } from "@/lib/cloud/account-routes";
import { buildProvider } from "@/lib/cloud/routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";
/// The `after` loop below runs this long at most; a build longer than that is
/// moved on by the pages reading it.
export const maxDuration = 800;

const LOOP_MS = 780_000;

/// Starts a build of the base and follows it from here while the function
/// lives; answers the project with it.
export const POST = accountRoute(async (_req, userId, { org, slug, via }) => {
  const provider = buildProvider();
  const { project, buildId } = await startBuild(userId, org, slug, provider, via);
  if (provider && buildId) {
    after(async () => {
      const until = Date.now() + LOOP_MS;
      while (Date.now() < until) {
        const going = await advanceBuild(provider, buildId).catch((e) => {
          console.error(`base build ${buildId}`, e);
          return true;
        });
        if (!going) return;
        await new Promise((r) => setTimeout(r, 3000));
      }
    });
  }
  return project;
});

/// Cancels the build in flight and deletes its machine.
export const DELETE = accountRoute((_req, userId, { org, slug, via }) => cancelBuild(userId, org, slug, buildProvider(), via));
