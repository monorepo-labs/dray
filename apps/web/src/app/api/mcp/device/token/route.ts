import { APIError } from "better-auth/api";

import { claimCode } from "@/lib/assistants";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// The agent asks here until its user has allowed the code, and then gets one
/// token. `authorization_pending` and `slow_down` are the plugin's own answers.
export async function POST(req: Request) {
  if (!MCP_ORIGIN) return Response.json({ error: "not_found" }, { status: 404 });
  const form = await req.formData().catch(() => null);
  const code = form?.get("device_code");
  if (typeof code !== "string" || !code.includes("."))
    return Response.json({ error: "invalid_grant" }, { status: 400 });
  try {
    return Response.json(await claimCode(code), { headers: { "Cache-Control": "no-store" } });
  } catch (e) {
    if (!(e instanceof APIError)) throw e;
    return Response.json(e.body, { status: e.statusCode });
  }
}
