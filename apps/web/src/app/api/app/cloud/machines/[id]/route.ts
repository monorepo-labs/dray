import { deleteMachine, userRoute } from "@/lib/cloud/routes";

export const runtime = "nodejs";

export const DELETE = userRoute<{ id: string }>((_req, cloud, userId, { id }) => deleteMachine(cloud, userId, id));
