import { headers } from "next/headers";

import type { Buyer } from "../billing";
import { origin } from "../origin";

/// The signed-in reader as Dodo's checkout sees them, sent back to the origin
/// they came from.
export async function buyer(user: { id: string; email: string; name: string }): Promise<Buyer> {
  const here = origin(new Request("http://localhost", { headers: await headers() }));
  return { userId: user.id, email: user.email, name: user.name, origin: here };
}
