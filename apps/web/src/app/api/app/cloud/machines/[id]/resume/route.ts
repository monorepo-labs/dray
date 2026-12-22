import { resumeMachine, userRoute } from "@/lib/cloud/routes";
import { origin } from "@/lib/origin";

export const runtime = "nodejs";

export const POST = userRoute<{ id: string }>((req, cloud, userId, { id }) => resumeMachine(cloud, userId, id, origin(req)));
