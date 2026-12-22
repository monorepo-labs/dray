import { startOAuth } from "@/lib/cloud/connection-oauth";

export const runtime = "nodejs";

/// Opened in a browser: off to the provider's consent page. Boat alone, and
/// only once Dray's boat OAuth app is configured.
export async function GET(req: Request, { params }: { params: Promise<{ provider: string }> }) {
  return startOAuth(req, (await params).provider);
}
