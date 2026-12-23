import { toNextJsHandler } from "better-auth/next-js";

import { auth } from "@/lib/auth";
import { nameResource } from "@/lib/mcp-oauth";

const handler = toNextJsHandler(auth);

export const GET = async (req: Request) => handler.GET(await nameResource(req));
export const POST = async (req: Request) => handler.POST(await nameResource(req));
