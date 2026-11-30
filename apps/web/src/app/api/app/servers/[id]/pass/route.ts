import { bearer, userForAppToken } from "@/lib/link";
import { serversFor, signPass } from "@/lib/team";

/// A five-minute pass into one team server, for a device's first connect.
/// The server checks the signature and its own member list, then answers a
/// device key, so this is asked once per device, never per reconnect. Not
/// logged: the site learns only that a pass was asked for.
export async function POST(req: Request, { params }: { params: Promise<{ id: string }> }) {
  const token = bearer(req);
  const user = token ? await userForAppToken(token) : null;
  if (!user) return Response.json({ error: "invalid_token" }, { status: 401 });
  const { id } = await params;
  const server = (await serversFor(user.id)).find((s) => s.id === id);
  if (!server) return Response.json({ error: "not_a_member" }, { status: 403 });
  const body = (await req.json().catch(() => null)) as { device?: unknown } | null;
  const device = typeof body?.device === "string" ? body.device.trim().slice(0, 80) : "";
  const pass = signPass({ aud: server.id, sub: user.id, name: user.name, image: user.image, device: device || "A device" });
  return Response.json({ pass, address: server.address });
}
