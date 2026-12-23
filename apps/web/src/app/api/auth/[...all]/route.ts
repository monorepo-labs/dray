import { toNextJsHandler } from "better-auth/next-js";

import { answerToken } from "@/lib/assistants";
import { auth } from "@/lib/auth";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

const handler = toNextJsHandler(auth);

export const GET = handler.GET;

export function POST(req: Request) {
  const token = MCP_ORIGIN && new URL(req.url).pathname === "/api/auth/oauth2/token";
  return token ? answerToken(req, handler.POST) : handler.POST(req);
}
