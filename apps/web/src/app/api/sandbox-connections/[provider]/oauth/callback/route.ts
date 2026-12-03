import { finishOAuth } from "@/lib/cloud/connection-oauth";

export const runtime = "nodejs";

/// Where the provider sends the browser back with a one-time code.
export async function GET(req: Request, { params }: { params: Promise<{ provider: string }> }) {
  return finishOAuth(req, (await params).provider);
}
