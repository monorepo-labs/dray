import { CODES_PER_CALLER, startCode } from "@/lib/assistants";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";
import { origin } from "@/lib/origin";
import { callerOf, overLimit } from "@/lib/rate";

/// An agent with a shell and no browser starts a sign-in (RFC 8628): it gets
/// a link and a code to show its user. `next` says what to do with them,
/// since a model reads this answer.
export async function POST(req: Request) {
  if (!MCP_ORIGIN) return Response.json({ error: "not_found" }, { status: 404 });
  const form = await req.formData().catch(() => null);
  const name = [...String(form?.get("client_name") ?? "")].slice(0, 80).join("").trim();
  if (!name)
    return Response.json(
      { error: "invalid_request", error_description: "Send client_name, the name your user knows you by." },
      { status: 400 },
    );
  if (await overLimit(`mcp-device:${callerOf(req)}`, CODES_PER_CALLER, 600))
    return Response.json({ error: "slow_down", error_description: "Too many codes. Wait ten minutes." }, { status: 429 });
  const code = await startCode(name);
  const poll = `${origin(req)}/api/mcp/device/token`;
  return Response.json({
    ...code,
    token_endpoint: poll,
    next: `Show your user this link and code, and ask them to open it and allow you: ${code.verification_uri_complete} (code ${code.user_code}). Then run: curl -s ${poll} -d device_code=${code.device_code} — again every ${code.interval} seconds while it answers authorization_pending. It answers access_token once they have allowed it.`,
  });
}
