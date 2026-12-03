import type { BetterAuthPlugin } from "better-auth";

/// Dray's own tables, declared as a Better Auth plugin so `pnpm db:migrate`
/// creates them beside the auth tables and one command keeps the database
/// whole. Nothing here adds endpoints; the rows are read and written with SQL.
///
/// `server` is a Dray server linked to an org. `serverAccess` is its allow
/// list: who may connect an assistant to it. A row there says nothing about
/// membership, so a check must also find the user in `member` — removing
/// someone from an org leaves their rows behind on purpose.
export const drayTables = {
  id: "dray-tables",
  schema: {
    server: {
      modelName: "server",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "cascade" },
        },
        name: { type: "string", required: true },
        linkedBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        linkedAt: { type: "date", required: true, defaultValue: () => new Date() },
        // The server's own credential, hashed. Lives on the row so deleting
        // the row — unlinking — revokes it with nothing else to remember.
        tokenHash: { type: "string", required: false, unique: true },
        // Moved at most once an hour as the server checks in; a link idle
        // past `SERVER_IDLE_DAYS` (`lib/link.ts`) is refused. Required with
        // a default so the migration starts every existing server's 90 days
        // at deploy rather than lapsing old ones at once.
        lastUsedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // A device-code link in flight: made by a server asking to be linked,
    // approved at /link, claimed by the server's poll and then deleted.
    serverLink: {
      modelName: "server_link",
      fields: {
        deviceCodeHash: { type: "string", required: true, unique: true },
        userCode: { type: "string", required: true, unique: true },
        name: { type: "string", required: true },
        // The row this server already holds, found by the credential it sent,
        // so approving moves that row rather than making a second one.
        serverId: {
          type: "string",
          required: false,
          references: { model: "server", field: "id", onDelete: "set null" },
        },
        // The credential that row held when the code was made. A claim moves
        // the row only while it still holds it, so a code minted under a
        // credential since replaced can't move the server again.
        serverTokenHash: { type: "string", required: false },
        expiresAt: { type: "date", required: true },
        organizationId: {
          type: "string",
          required: false,
          references: { model: "organization", field: "id", onDelete: "cascade" },
        },
        approvedBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "cascade" },
        },
        denied: { type: "boolean", required: true, defaultValue: false },
      },
    },
    // An app signed in to an account. Its own credential, hashed, good for
    // saying who you are and nothing else, and refused once `createdAt` is
    // past `APP_TOKEN_LIFE_DAYS` (`lib/link.ts`). No `expiresAt` column: the
    // migration would fill existing rows with now() and expire them all.
    appSession: {
      modelName: "app_session",
      fields: {
        userId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "user", field: "id", onDelete: "cascade" },
        },
        tokenHash: { type: "string", required: true, unique: true },
        // The machine the app runs on, as its server named itself.
        name: { type: "string", required: true },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        // `desktop`, `ios`, `android` or `cli`, as the app said at sign-in.
        app: { type: "string", required: true, defaultValue: "desktop" },
        // Moved at most once an hour, with where the app was seen from.
        lastUsedAt: { type: "date", required: false },
        ip: { type: "string", required: false },
        location: { type: "string", required: false },
      },
    },
    // Every rate limit on the site (`lib/rate.ts`): one counter per phone
    // handle, caller address or emailed address, hashed, keyed on `id`. Named
    // for the push relay, its first user. Nothing of a message is ever kept.
    pushRate: {
      modelName: "push_rate",
      fields: {
        windowStart: { type: "number", required: true },
        count: { type: "number", required: true },
      },
    },
    serverAccess: {
      modelName: "server_access",
      fields: {
        serverId: {
          type: "string",
          required: true,
          references: { model: "server", field: "id", onDelete: "cascade" },
        },
        userId: {
          type: "string",
          required: true,
          references: { model: "user", field: "id", onDelete: "cascade" },
        },
      },
      indexes: [{ fields: ["serverId", "userId"], unique: true }],
    },
    // A user's own sandbox provider account (#1798), where Dray makes their
    // task machines on their bill. One per provider. `secret` is sealed by
    // `cloud/vault.ts`, bound to the user and provider, and never leaves the
    // server: an API key, or for OAuth the JSON of its two tokens.
    sandboxConnection: {
      modelName: "sandbox_connection",
      fields: {
        userId: {
          type: "string",
          required: true,
          references: { model: "user", field: "id", onDelete: "cascade" },
        },
        provider: { type: "string", required: true },
        // `api_key` or `oauth`.
        method: { type: "string", required: true },
        secret: { type: "string", required: true },
        // An API key's last four characters, so the reader can tell keys apart.
        hint: { type: "string", required: false },
        // Who the provider says the credential belongs to, from the last check.
        account: { type: "string", required: false },
        // The provider org machines bill to; null bills the account's default.
        org: { type: "string", required: false },
        // OAuth alone: the scopes the user granted, and when the access token lapses.
        scope: { type: "string", required: false },
        accessExpiresAt: { type: "date", required: false },
        checkedAt: { type: "date", required: false },
        // The provider's code for why the last check or refresh failed, null
        // while it works, so a list can show a broken connection unasked.
        lastError: { type: "string", required: false },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
      indexes: [{ fields: ["userId", "provider"], unique: true }],
    },
  },
} satisfies BetterAuthPlugin;
