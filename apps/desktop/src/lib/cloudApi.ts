import { SIGNED_OUT } from "@/lib/scriptErrors";
import { invoke, LOCAL } from "@/lib/transport";
import type { DrayAccountState } from "@/types/events";

/// One call under the site's `/api/app/cloud`, through the local server's
/// sign-in. Signed out it rejects with [`SIGNED_OUT`] and asks nothing: a
/// reader who skipped sign-in has no Cloud to ask about.
export async function cloudCall<T>(method: string, path: string, body?: unknown): Promise<T> {
  // Asked each time, not remembered: a sign-in must count from the next call.
  const account = await invoke<DrayAccountState>("account_state", {}, LOCAL).catch(() => null);
  if (account && !account.user) throw SIGNED_OUT;
  return invoke<T>("cloud_api", { method, path, body: body ?? null }, LOCAL);
}
