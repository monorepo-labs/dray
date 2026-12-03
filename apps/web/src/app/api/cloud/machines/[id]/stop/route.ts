import { route, stopMachine } from "@/lib/cloud/routes";

export const runtime = "nodejs";

export const POST = route(
  "client",
  async (_req, cloud, ctx: { params: Promise<{ id: string }> }) =>
    stopMachine(cloud, (await ctx.params).id),
);
