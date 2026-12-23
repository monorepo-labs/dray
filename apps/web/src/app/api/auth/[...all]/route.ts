import { toNextJsHandler } from "better-auth/next-js";

import { answerToken } from "@/lib/assistants";
import { auth } from "@/lib/auth";
import { MCP_ORIGIN, nameResource } from "@/lib/mcp-oauth";

const handler = toNextJsHandler(auth);

export const GET = async (req: Request) => handler.GET(await nameResource(req));

export async function POST(req: Request) {
  const asked = await nameResource(req);
  const token = MCP_ORIGIN && new URL(req.url).pathname === "/api/auth/oauth2/token";
  return token ? answerToken(asked, handler.POST) : handler.POST(asked);
}
