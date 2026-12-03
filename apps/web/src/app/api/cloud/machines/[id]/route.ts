import { deleteMachine, route } from "@/lib/cloud/routes";

export const runtime = "nodejs";

export const DELETE = route(
  "client",
  async (_req, cloud, ctx: { params: Promise<{ id: string }> }) =>
    deleteMachine(cloud, (await ctx.params).id),
);
