import { heartbeat, route } from "@/lib/cloud/routes";

export const runtime = "nodejs";

export const POST = route("machine", async (req, cloud) => heartbeat(cloud, req));
