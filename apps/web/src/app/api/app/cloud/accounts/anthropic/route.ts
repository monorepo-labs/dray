import { removeAnthropicKey, saveAnthropicKey } from "@/lib/cloud/agent-login";
import { accountRoute } from "@/lib/cloud/account-routes";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

/// Saves the reader's own Anthropic API key, which Claude runs on in their
/// Cloud machines: `{key}`. Answers its last four characters, never the key.
export const PUT = accountRoute(async (req, userId) => saveAnthropicKey(userId, await req.json().catch(() => null)));

/// Forgets the key.
export const DELETE = accountRoute((_req, userId) => removeAnthropicKey(userId));
