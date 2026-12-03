import { after } from "next/server";
import { boatProvider } from "./boat.ts";
import { cloudRoute, PLAN } from "./cloud.ts";
import { instaboxProvider } from "./instabox.ts";
import type { Provider } from "./provider.ts";

export { deleteMachine, githubToken, heartbeat, machines, resumeMachine, startMachine, stopMachine } from "./cloud.ts";

/// The provider this deployment names in `DRAY_CLOUD_PROVIDER` (boat when
/// unset), or null when it is unknown or its key is missing.
function providerFromEnv(): Provider | null {
  switch (process.env.DRAY_CLOUD_PROVIDER || "boat") {
    case "boat":
      if (!process.env.BOAT_API_KEY) return null;
      return boatProvider({
        apiKey: process.env.BOAT_API_KEY,
        apiUrl: process.env.BOAT_API_URL,
        org: process.env.BOAT_ORG,
        plan: PLAN,
        background: after,
      });
    case "instabox":
      if (!process.env.INSTABOX_API_KEY) return null;
      return instaboxProvider({
        apiKey: process.env.INSTABOX_API_KEY,
        apiUrl: process.env.INSTABOX_API_URL,
        plan: PLAN,
        background: after,
      });
    default:
      return null;
  }
}

export const route = cloudRoute(providerFromEnv);
