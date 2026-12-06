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
        // What the server says of itself on check-in: its OS (`macos`,
        // `linux`, `windows`) and its tasks not settled.
        os: { type: "string", required: false },
        taskCount: { type: "number", required: false },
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
    // What a user's Cloud machines run an agent on (#1858): `anthropic` is the
    // user's own Anthropic API key, which Claude runs on there. `secret` is
    // sealed by `cloud/vault.ts`, bound to the user and agent, and leaves the
    // server only for one of that user's machines, which holds it in memory.
    // A `claude` row is a subscription token from before that rule: no code
    // reads or writes one, and deleting them waits on a decision.
    agentLogin: {
      modelName: "agent_login",
      fields: {
        userId: {
          type: "string",
          required: true,
          references: { model: "user", field: "id", onDelete: "cascade" },
        },
        // What the secret is: an Anthropic API key, or a kept subscription token.
        agent: { type: "string", required: true },
        secret: { type: "string", required: true },
        // The token's last four characters, so the reader can tell logins apart.
        hint: { type: "string", required: false },
        expiresAt: { type: "date", required: false },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
      indexes: [{ fields: ["userId", "agent"], unique: true }],
    },
    // Dray Cloud (#1810). An org's plan, kept in step with Dodo by
    // `billing/webhook.ts`. A Free org that has paid for anything has a row
    // too, holding its Dodo customer. Money records restrict an org's delete
    // (#1814): the hook in `auth.ts` refuses it with a sentence first.
    // Cloud is open on a paid plan or a credit balance, never on a row existing.
    cloudPlan: {
      modelName: "cloud_plan",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          unique: true,
          references: { model: "organization", field: "id", onDelete: "restrict" },
        },
        plan: { type: "string", required: true },
        priceCents: { type: "number", required: true },
        // Cloud spend the plan includes each period. Rates are per machine
        // size, kept on each `machine_run` as it starts.
        includedCents: { type: "number", required: true },
        periodStart: { type: "date", required: true },
        periodEnd: { type: "date", required: true },
        // `active`, `past_due` or `canceled`.
        status: { type: "string", required: true },
        // Dodo's customer and subscription, once the org has paid for anything.
        // A Free org has a customer and no subscription.
        dodoCustomerId: { type: "string", required: false, unique: true },
        dodoSubscriptionId: { type: "string", required: false, unique: true },
        // Ends at `periodEnd` rather than renewing. Null reads as false: a
        // table created fresh gets no default, and older inserts name no value.
        cancelAtPeriodEnd: { type: "boolean", required: false, defaultValue: false },
        // A downgrade waiting for `periodEnd`.
        nextPlan: { type: "string", required: false },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // One billing period of an org, open until it ends: what it included and,
    // once closed, what it used. A renewal moves `cloud_plan`'s period on, so
    // this is where a past period's overage is worked out, and closing it is
    // what writes the period's one `usage` debit.
    cloudPeriod: {
      modelName: "cloud_period",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          references: { model: "organization", field: "id", onDelete: "restrict" },
        },
        periodStart: { type: "date", required: true },
        periodEnd: { type: "date", required: true },
        plan: { type: "string", required: true },
        includedCents: { type: "number", required: true },
        usedCents: { type: "number", required: false },
        closedAt: { type: "date", required: false },
      },
      indexes: [{ fields: ["organizationId", "periodStart"], unique: true }],
    },
    // An org's credits as a ledger: the balance is the sum, and every change
    // keeps its kind.
    cloudCredit: {
      modelName: "cloud_credit",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "restrict" },
        },
        // Positive for a top-up, negative for spend past the plan.
        amountCents: { type: "number", required: true },
        // `topup`, `trial`, `usage`, `refund`, `grant` or `adjustment`,
        // checked by the database. A trial is one per org and one per user,
        // by partial unique indexes the migration adds.
        kind: { type: "string", required: true },
        note: { type: "string", required: false },
        // The Dodo payment, refund or dispute behind it, so a webhook
        // delivered twice credits once.
        paymentId: { type: "string", required: false, unique: true },
        // A refund's or dispute's top-up, by its payment, so refunds of one
        // payment never take back more than it bought.
        refundOf: { type: "string", required: false, index: true },
        // Who took a trial.
        userId: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        // The period a `usage` debit closes, one debit each.
        periodId: {
          type: "string",
          required: false,
          references: { model: "cloud_period", field: "id", onDelete: "restrict" },
        },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // Every Dodo webhook applied, by its `webhook-id`, written in the same
    // transaction as what it changed: a redelivery finds its row and stops.
    billingEvent: {
      modelName: "billing_event",
      fields: {
        type: { type: "string", required: true },
        // The org and the Dodo object (subscription, payment, refund or
        // dispute) it was about, to audit by.
        organizationId: {
          type: "string",
          required: false,
          index: true,
          references: { model: "organization", field: "id", onDelete: "set null" },
        },
        objectId: { type: "string", required: false, index: true },
        receivedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // The Dray GitHub App's install on a GitHub owner: one per owner, however
    // many orgs hold that owner, so an org never keeps a copy of its own.
    githubInstallation: {
      modelName: "github_installation",
      fields: {
        // GitHub's numeric id for the user or org, which outlives a rename.
        githubAccountId: { type: "number", bigint: true, required: true, unique: true },
        login: { type: "string", required: true },
        installationId: { type: "number", bigint: true, required: true, unique: true },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // The GitHub owners an org holds: a repo under one runs its Cloud tasks
    // there. One owner in two of a user's orgs is asked about. Written only by
    // `cloud/github-owners.ts`, which proves per org that the user linking
    // it owns that GitHub account or administers that GitHub org.
    orgGithubAccount: {
      modelName: "org_github_account",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "cascade" },
        },
        githubAccountId: { type: "number", bigint: true, required: true, index: true },
        login: { type: "string", required: true },
        // Who proved ownership for this org, and when.
        verifiedBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        verifiedAt: { type: "date", required: true, defaultValue: () => new Date() },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
      indexes: [{ fields: ["organizationId", "githubAccountId"], unique: true }],
    },
    // A repo's base on Cloud: what its machines start from. `env` is sealed
    // by `cloud/vault.ts`, bound to the org and the repo; `envNames` lets a
    // list count and name the variables without opening it.
    cloudProject: {
      modelName: "cloud_project",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "cascade" },
        },
        repoId: { type: "number", bigint: true, required: false },
        slug: { type: "string", required: true },
        branch: { type: "string", required: true },
        // `not_set_up`, `building`, `ready` or `failed`.
        status: { type: "string", required: true },
        runtime: { type: "string", required: true },
        install: { type: "string", required: true },
        workspace: { type: "string", required: false },
        // [{ name, path, enabled, build, test }]
        apps: { type: "json", required: true },
        env: { type: "string", required: false },
        envNames: { type: "json", required: true },
        // The names marked sensitive (#1856): their values go to a build's
        // machine and are never opened for a person again. Null reads as none.
        envSensitive: { type: "json", required: false },
        // Who last changed the setup a build would run, for the Build button.
        changedBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        // The provider's image once a base is built.
        snapshot: { type: "string", required: false },
        builtAt: { type: "date", required: false },
        createdBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
      indexes: [{ fields: ["organizationId", "slug"], unique: true }],
    },
    // One Cloud task's machine. Its id outlives the provider's machine: a task
    // idle a day is archived to R2, its machine deleted, and restored on a new
    // one at the next message. Serve token and heartbeat secret derive from it.
    cloudMachine: {
      modelName: "cloud_machine",
      fields: {
        // The repo's org, which pays. Restrict: the row is the only record of
        // a provider machine and its R2 archive, so it goes only after them.
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "restrict" },
        },
        // Who started it: they and the org's owners and admins act on it.
        userId: {
          type: "string",
          required: false,
          index: true,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        // `task`, one task's machine, or `bot`, a bot's own, which only ever
        // pauses and is never snapshotted or deleted for idleness.
        kind: { type: "string", required: true, defaultValue: "task" },
        // `owner/name`; empty for a bot's machine, which no one repo owns.
        slug: { type: "string", required: true },
        // A `MACHINES` id in `lib/plans.ts`.
        size: { type: "string", required: true },
        // `awake`, `paused`, `archived` or `deleted`.
        state: { type: "string", required: true },
        // The provider's machine; null while archived or deleted.
        providerId: { type: "string", required: false, unique: true },
        // What a task keeps once its machine goes after a day idle:
        // `{snapshot, ready}`, the provider's snapshot of its disk by name; or,
        // from before snapshots, the session ids archived in R2 at
        // `cloud-archives/<id>/<session>.tar.gz`. Null keeps the machine.
        archived: { type: "json", required: false },
        // Since when its idle report says idle: starts the pause and delete clocks.
        idleSince: { type: "date", required: false },
        // A bot's next routine, off its heartbeat: a paused bot's machine is
        // woken for it, since a paused one runs nothing. Null for a task.
        wakeAt: { type: "date", required: false },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
        updatedAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // One Cloud machine run, start to end, a task's, a bot's or a base
    // build's: the one record usage and billing read. An open run counts to `lastSeenAt`, never to now, so a machine
    // that went quiet stops costing. One open run per machine (hand SQL).
    // `perHourCents` is the size's rate when it started (`lib/plans.ts`), so
    // a later price change never rewrites what a run cost.
    machineRun: {
      modelName: "machine_run",
      fields: {
        // Restrict: what an org was billed outlives anything deleted.
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "restrict" },
        },
        // Who started it.
        userId: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        // The `cloud_machine` it woke, so one task's runs stay together
        // across a restore onto a new provider machine. Null for a base
        // build's run, whose machine is no `cloud_machine`.
        machineId: {
          type: "string",
          required: false,
          index: true,
          references: { model: "cloud_machine", field: "id", onDelete: "restrict" },
        },
        // The `cloud_base_build` it ran, for a build's run. No foreign key:
        // a project deleted takes its builds, and what it was billed stays.
        buildId: { type: "string", required: false, index: true },
        // A `MACHINES` id in `lib/plans.ts`.
        size: { type: "string", required: true },
        // The task it ran, by its title.
        task: { type: "string", required: false },
        startedAt: { type: "date", required: true, defaultValue: () => new Date() },
        // Null while it runs.
        endedAt: { type: "date", required: false },
        // The machine's last heartbeat, or its start: where an open run is
        // counted to, and where a reaper closes one that went quiet.
        lastSeenAt: { type: "date", required: false },
        perHourCents: { type: "number", required: true },
      },
      indexes: [{ fields: ["organizationId", "startedAt"] }],
    },
    // Who did what to a project on Cloud, for the org's owners and admins to
    // read and to trace a breach by (#1856): every env var added, replaced,
    // removed, marked sensitive or revealed, every change to the setup's
    // commands, every build started, and every one of those refused. Who, when, which project, which
    // names, and the app and machine it came from; never an env value.
    // Outlives the project and the user, whose email at the time is kept
    // beside the id. Named for where it began.
    cloudEnvAudit: {
      modelName: "cloud_env_audit",
      fields: {
        organizationId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "organization", field: "id", onDelete: "cascade" },
        },
        projectId: {
          type: "string",
          required: false,
          references: { model: "cloud_project", field: "id", onDelete: "set null" },
        },
        slug: { type: "string", required: true },
        userId: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        actor: { type: "string", required: true },
        // `add`, `replace`, `remove`, `sensitive` or `reveal` for env vars
        // (`set` on a row from before add and replace were told apart),
        // `setup` for its commands, `build` for a build started, `refused`
        // for any of those tried by someone the project isn't open to.
        action: { type: "string", required: true },
        // The variables, or the setup fields that changed; none for a build;
        // for `refused`, what was tried: `reveal`, `edit`, `build`.
        names: { type: "json", required: true },
        // Where it was done from: the app kind (`desktop`, `ios`, `android`,
        // `cli`, or `web` for a browser on the site), that app's machine as
        // its sign-in named it, and the caller's address and rough place.
        // Null on a row from before they were kept.
        app: { type: "string", required: false },
        machine: { type: "string", required: false },
        ip: { type: "string", required: false },
        location: { type: "string", required: false },
        // A setup change's fields, each `[before, after]`; a build's id.
        detail: { type: "json", required: false },
        createdAt: { type: "date", required: true, defaultValue: () => new Date() },
      },
    },
    // One build of a project's base.
    cloudBaseBuild: {
      modelName: "cloud_base_build",
      fields: {
        projectId: {
          type: "string",
          required: true,
          index: true,
          references: { model: "cloud_project", field: "id", onDelete: "cascade" },
        },
        // `building`, `ready`, `failed` or `canceled`.
        status: { type: "string", required: true },
        // [{ name, detail, state, ms }]
        steps: { type: "json", required: true },
        // The newest lines of output, env values masked.
        log: { type: "json", required: true },
        // The provider's id for the machine the build ran on, never a
        // cloud_machine id: a build machine is no task's.
        providerMachineId: { type: "string", required: false },
        // The provider's image this build saved, so an old base can be found
        // and cleaned up once a newer one replaces it on the project.
        snapshot: { type: "string", required: false },
        startedBy: {
          type: "string",
          required: false,
          references: { model: "user", field: "id", onDelete: "set null" },
        },
        startedAt: { type: "date", required: true, defaultValue: () => new Date() },
        endedAt: { type: "date", required: false },
      },
    },
  },
} satisfies BetterAuthPlugin;
