import { machines, route, startMachine } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";
// Without it a GET that answers 404 before touching the request is prerendered
// at build, and stays a 404 after `DRAY_CLOUD_KEY` is set.
export const dynamic = "force-dynamic";

export const GET = route("client", async (_req, cloud) => Response.json(await machines(cloud)));

// The origin is where a new machine heartbeats back to.
export const POST = route("client", async (req, cloud) =>
  startMachine(cloud, origin(req), await req.json().catch(() => null)),
);
