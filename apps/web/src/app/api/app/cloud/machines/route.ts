import { listMachines, startMachine, userRoute } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// The signed-in user's Cloud machines, each with its own serve token.
export const GET = userRoute((_req, cloud, userId) => listMachines(cloud, userId));

/// A new machine for one task: `{repo, org?, size?, task?}`.
export const POST = userRoute(async (req, cloud, userId) => startMachine(cloud, userId, origin(req), await req.json().catch(() => null)));
