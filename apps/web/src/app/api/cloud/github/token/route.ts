import { githubToken, route } from "@/lib/cloud/routes";

export const runtime = "nodejs";

export const POST = route("grant", async (req, cloud) => githubToken(cloud, req));
