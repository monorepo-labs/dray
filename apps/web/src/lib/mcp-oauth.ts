import { cimd } from "@better-auth/cimd";
import { fetchClientMetadataResource } from "@better-auth/cimd/node";
import { oauthDeviceAuthorization, oauthProvider } from "@better-auth/oauth-provider";
import type { BetterAuthPlugin } from "better-auth";
import { jwt } from "better-auth/plugins/jwt";

/// Where assistants connect, `https://mcp.drayhq.com`. Unset, the site is no
/// sign-in server at all: the plugins below stay out, since Better Auth refuses
/// every sign-in, not only an assistant's, while a table they list is missing.
export const MCP_ORIGIN = process.env.MCP_ORIGIN?.replace(/\/+$/, "") || null;

/// The one thing a token is for (RFC 8707). People add `MCP_ORIGIN` itself;
/// every token keeps this name, the one they were first given, so those from
/// before the root was an address go on working.
export const MCP_RESOURCE = `${MCP_ORIGIN}/mcp`;
/// The root as clients write it: some put a slash after it.
const ROOTS = [MCP_ORIGIN, `${MCP_ORIGIN}/`];

export const READ = "dray:read";
export const FULL = "dray:full";
/// What makes a sign-in outlive the browser session it was allowed in.
const OFFLINE = "offline_access";
const SCOPES = [READ, FULL, OFFLINE];

/// How long an assistant stays connected unused.
export const ASSISTANT_IDLE_DAYS = 30;

/// Which servers each connection reaches: one row naming no server for "Any
/// of my servers", or one for each server ticked. No rows at all reach
/// nothing, so unlinking the last ticked server never widens a connection. A
/// connection is its `oauthConsent` row, so signing it out or unlinking the
/// server takes these along. Here rather than in `drayTables`, since the
/// table it points at only exists with the plugins below.
const connectionServers = {
  id: "dray-connection-servers",
  schema: {
    connectionServer: {
      modelName: "connection_server",
      fields: {
        connectionId: {
          type: "string",
          required: true,
          references: { model: "oauthConsent", field: "id", onDelete: "cascade" },
        },
        serverId: {
          type: "string",
          required: false,
          references: { model: "server", field: "id", onDelete: "cascade" },
        },
      },
      // Not unique: Better Auth refuses that over a field that may be null.
      // Two rows alike change nothing, since a row is only ever looked for.
      indexes: [{ fields: ["connectionId", "serverId"] }],
    },
  },
} satisfies BetterAuthPlugin;

/// drayhq.com as the sign-in server for `MCP_ORIGIN`. Tokens are opaque rows,
/// never JWTs, so signing an assistant out bites on its next call.
export function mcpPlugins() {
  if (!MCP_ORIGIN) return [];
  return [
    // Signs a server's ticket to the MCP service and a person's permits for
    // it, both checked against `/api/auth/jwks`. The session-JWT header is
    // off: nothing here reads it, and every `getSession` would sign one.
    jwt({ jwks: { keyPairConfig: { alg: "EdDSA", crv: "Ed25519" } }, disableSettingJwtHeader: true }),
    oauthProvider({
      loginPage: "/connect/login",
      consentPage: "/connect",
      scopes: SCOPES,
      resources: [MCP_RESOURCE],
      enforcePerClientResources: false,
      disableJwtPlugin: true,
      grantTypes: ["authorization_code", "refresh_token"],
      refreshTokenExpiresIn: ASSISTANT_IDLE_DAYS * 86400,
      // An answer lost on the way back would otherwise sign the assistant
      // out: its retry with the spent token reads as theft.
      refreshTokenReuseInterval: 30,
      allowDynamicClientRegistration: true,
      allowUnauthenticatedClientRegistration: true,
      // Grok and older Claude Code register `cursor://…` and loopback
      // addresses without saying they are native apps.
      clientRegistrationDefaultApplicationType: "infer",
      prefix: { opaqueAccessToken: "dma_", refreshToken: "dmr_", clientSecret: "dms_" },
      clientPrivileges: () => false,
      resourcePrivileges: () => false,
      // By address, and a cloud assistant's users share a few of those.
      rateLimit: {
        token: { window: 60, max: 600 },
        authorize: { window: 60, max: 120 },
        register: { window: 60, max: 300 },
        revoke: { window: 60, max: 300 },
      },
    }),
    cimd({
      fetchClientMetadataResource,
      metadataProfile: "mcp-2026-07-28",
      metadataStaleIfError: "24h",
    }),
    oauthDeviceAuthorization({ verificationUri: "/connect/code", expiresIn: "15m" }),
    connectionServers,
  ];
}

/// The same request with the root read as `MCP_RESOURCE`. Done to the request
/// itself, since the plugin reads a form's `resource` again from its text.
export async function nameResource(req: Request): Promise<Request> {
  if (!MCP_ORIGIN) return req;
  if (req.method === "GET") {
    const url = new URL(req.url);
    return renamed(url.searchParams) ? new Request(url, { headers: req.headers }) : req;
  }
  if (!req.headers.get("content-type")?.toLowerCase().includes("application/x-www-form-urlencoded")) return req;
  const form = new URLSearchParams(await req.clone().text());
  if (!renamed(form)) return req;
  const headers = new Headers(req.headers);
  headers.delete("content-length");
  return new Request(req.url, { method: req.method, headers, body: form.toString() });
}

/// Whether `params` named the root, which now read `MCP_RESOURCE`.
function renamed(params: URLSearchParams): boolean {
  const asked = params.getAll("resource");
  if (!asked.some((r) => ROOTS.includes(r))) return false;
  params.delete("resource");
  for (const r of new Set(asked.map((r) => (ROOTS.includes(r) ? MCP_RESOURCE : r)))) params.append("resource", r);
  return true;
}

type Asked = { path?: string; query?: Record<string, unknown>; body?: unknown; authorizeSettings?: unknown };

/// What an assistant's own request leaves out or gets wrong, put right before
/// the plugin reads it; null where there is nothing to change.
export function prepareMcpRequest(ctx: Asked): { query?: object; body?: object } | null {
  if (!MCP_ORIGIN) return null;
  // The plugin runs authorize again itself once the reader has allowed, with
  // settings no request can carry. That pass must keep what they allowed.
  if (ctx.path === "/oauth2/authorize" && !ctx.authorizeSettings) {
    return {
      ...(ctx.query && { query: prepareAuthorize(ctx.query) }),
      ...(isRecord(ctx.body) && { body: prepareAuthorize(ctx.body) }),
    };
  }
  if (ctx.path === "/oauth2/register" && isRecord(ctx.body)) {
    const asked = ctx.body.grant_types;
    const grants = Array.isArray(asked) ? asked : ["authorization_code"];
    if (grants.includes("authorization_code") && !grants.includes("refresh_token"))
      return { body: { ...ctx.body, grant_types: [...grants, "refresh_token"] } };
  }
  return null;
}

function prepareAuthorize({ max_age: _, ...params }: Record<string, unknown>) {
  const asked = String(params.scope ?? "").split(/\s+/).filter(Boolean);
  // Full always comes with Read, so the allow page can narrow it to that.
  const scopes = asked.includes(READ) && !asked.includes(FULL) ? asked : [READ, FULL, ...asked];
  return {
    ...params,
    scope: [...new Set([...scopes, OFFLINE])].join(" "),
    // Always asked: any program can claim a public client's id, so a yes
    // given once must not answer for the next. Naming `consent` alone also
    // drops `login`, which would send a signed-in reader in circles.
    prompt: "consent",
  };
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
