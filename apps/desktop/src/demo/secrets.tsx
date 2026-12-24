import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import React, { useEffect, useRef, useState, type ReactNode } from "react";
import ReactDOM from "react-dom/client";

import EventRow from "@/components/chat/EventRow";
import MachineIcon from "@/components/MachineIcon";
import PermissionRequest from "@/components/chat/PermissionRequest";
import SecretRequest, { SecretGroupRequest } from "@/components/chat/SecretRequest";
import VaultUnlockCard from "@/components/chat/VaultUnlock";
import { SettingsHeaderSlot } from "@/components/settings/headerAction";
import SecretsSettings, { SecretDialog } from "@/components/settings/SecretsSettings";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { SecretPartiesContext, type SecretParties } from "@/hooks/useSecretParties";
import { noteSession } from "@/lib/transport";
import { tooManyTries } from "@/lib/vaultWait";
import type { AgentEvent, ServerInfo, VaultStatus } from "@/types/events";
import "../App.css";

/// Every state of a secret card, the lines a closed one leaves, and Settings →
/// Secrets, through the real components. The server is faked in the page:
/// answering a card waits as the round trip would and changes nothing else.

const TASK = "01a21700-demo-task-log-gh-in";
const BOT_CHAT = "01a21700-demo-bot-chat";
const REMOTE_TASK = "01a21700-demo-remote-task";
/// A task on remotebox, whose vault is a passphrase one and starts locked.
const LOCKED_TASK = "01a21700-demo-locked-task";
noteSession(LOCKED_TASK, "remotebox");
const BOT = { id: "01a213f2-8a97-775f-b633-8793b2e29311", title: "Dray Bot", avatar: { shape: "round", hue: 210 } };

const parties: SecretParties = {
  botOf: () => BOT,
  open: (party) => console.info("open", party.title),
};

const SERVERS: ServerInfo[] = [
  { id: "remotebox", name: "remotebox", status: "connected" } as ServerInfo,
  { id: "boat-dray", name: "boat-dray", status: "connected", kind: "boat" } as ServerInfo,
];
const SAVED: Record<string, { name: string; modified: string; always?: boolean }[]> = {
  local: [
    { name: "GITHUB_TOKEN", modified: "2026-11-20T09:12:00Z", always: true },
    { name: "NPM_TOKEN", modified: "2026-11-02T16:40:00Z" },
    { name: "OPENAI_API_KEY", modified: "2026-10-28T11:05:00Z" },
  ],
  remotebox: [
    { name: "CLOUDFLARE_API_TOKEN", modified: "2026-11-24T18:30:00Z" },
    { name: "DATABASE_URL", modified: "2026-10-30T10:00:00Z" },
    { name: "RESEND_API_KEY", modified: "2026-12-09T15:20:00Z" },
  ],
  "boat-dray": [],
};
/// Each machine's vault, moved by the Settings page's buttons: This Mac's is
/// the Keychain's, remotebox's a passphrase one (correct horse) that starts
/// locked, boat-dray's a passphrase one with none set yet.
const VAULT: Record<string, VaultStatus> = {
  local: { keeper: "keychain", state: "open" },
  remotebox: { keeper: "passphrase", state: "locked" },
  "boat-dray": { keeper: "passphrase", state: "no_passphrase" },
};
const PASSPHRASE: Record<string, string> = { remotebox: "correct horse" };
/// The server's own limit: five wrong tries, then a wait that doubles.
const WRONG: Record<string, { count: number; until: number }> = {};
const tryPassphrase = (server: string, passphrase: string) => {
  const tries = (WRONG[server] ??= { count: 0, until: 0 });
  const left = tries.until - Date.now();
  if (left > 0) throw tooManyTries(left);
  if (passphrase === PASSPHRASE[server]) return void delete WRONG[server];
  if (++tries.count < 5) throw "wrong passphrase";
  const wait = Math.min(60_000 * 2 ** (tries.count - 5), 3_600_000);
  tries.until = Date.now() + wait;
  tell(server, "vault_changed", { ...VAULT[server], retryAfterMs: wait });
  throw tooManyTries(wait);
};

/// An event from `server`, as the app's transport receives one.
const tell = (server: string, event: string, payload: unknown) =>
  void (server === "local" ? emit(event, payload) : emit("server_event", { server, event, payload }));
const moveVault = (server: string, next: Partial<VaultStatus>) => {
  VAULT[server] = { ...VAULT[server], ...next };
  tell(server, "vault_changed", VAULT[server]);
  return VAULT[server];
};
const changed = (server: string) => tell(server, "secrets_changed", null);
const wait = () => new Promise((r) => setTimeout(r, 600));

mockIPC(
  async (cmd, args) => {
    const call =
      cmd === "server_invoke"
        ? (args as { server: string; cmd: string; args: Record<string, unknown> })
        : { server: "local", cmd, args: args as Record<string, unknown> };
    const { server } = call;
    const a = call.args ?? {};
    switch (call.cmd) {
      case "list_servers":
        return SERVERS;
      case "local_server":
        return null;
      case "list_secrets":
        return [...(SAVED[server] ?? [])];
      case "vault_status":
        return VAULT[server];
      case "unlock_vault": {
        await wait();
        const vault = VAULT[server];
        // A keystore's Unlock asks it again, no passphrase.
        if (vault.keeper !== "passphrase") return moveVault(server, { state: "open" });
        const passphrase = String(a.passphrase ?? "");
        if (vault.state === "no_passphrase") {
          if (passphrase.length < 8) throw "use at least 8 characters";
          PASSPHRASE[server] = passphrase;
        } else {
          tryPassphrase(server, passphrase);
        }
        return moveVault(server, { state: "open" });
      }
      case "lock_vault":
        if (VAULT[server].keeper !== "passphrase") throw "the Keychain keeps this vault's key, so it cannot be locked";
        return moveVault(server, { state: "locked" });
      case "change_vault_passphrase":
        await wait();
        tryPassphrase(server, String(a.old));
        PASSPHRASE[server] = String(a.new);
        return moveVault(server, { state: "open" });
      case "reset_vault":
        await wait();
        SAVED[server] = [];
        delete PASSPHRASE[server];
        delete WRONG[server];
        changed(server);
        return moveVault(server, { state: VAULT[server].keeper === "passphrase" ? "no_passphrase" : "open" });
      case "save_secret": {
        await wait();
        if (VAULT[server].state === "locked") throw "the vault on this machine is locked";
        if (VAULT[server].state === "no_passphrase") {
          PASSPHRASE[server] = String(a.passphrase);
          moveVault(server, { state: "open" });
        }
        const name = String(a.name);
        const old = SAVED[server].find((s) => s.name === name);
        SAVED[server] = [
          ...SAVED[server].filter((s) => s.name !== name),
          { name, modified: new Date().toISOString(), always: old?.always },
        ].sort((x, y) => x.name.localeCompare(y.name));
        changed(server);
        return null;
      }
      case "delete_secret":
        await wait();
        SAVED[server] = SAVED[server].filter((s) => s.name !== a.name);
        changed(server);
        return null;
      case "set_secret_always":
        SAVED[server] = SAVED[server].map((s) => (s.name === a.name ? { ...s, always: !!a.on } : s));
        changed(server);
        return null;
      case "answer_secret_requests":
        await wait();
        if (VAULT[server].state === "locked" && a.passphrase) {
          tryPassphrase(server, String(a.passphrase));
          moveVault(server, { state: "open" });
        }
        return null;
      case "secret_delivery_key":
        return "demo-public-key";
      case "seal_secret_for":
        await wait();
        return { ephemeral: "demo-ephemeral", sealed: "demo-sealed" };
      case "answer_secret_request":
        await wait();
        return null;
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

let seq = 0;
const event = (sessionId: string, payload: unknown): AgentEvent =>
  ({
    id: `e${seq}`,
    sessionId,
    harness: "claude_code",
    seq: seq++,
    ts: new Date().toISOString(),
    turnId: null,
    subagent: null,
    payload,
  }) as AgentEvent;

const remote = {
  sessionId: REMOTE_TASK,
  title: "Deploy the worker",
  machine: "remotebox",
  machineId: "remotebox",
  requestId: "r1",
  keeps: true,
};
const answered = (sessionId: string, outcome: string, extra: Record<string, unknown> = {}) =>
  event(sessionId, { type: "secret_answered", requestId: `a${seq}`, name: "GITHUB_TOKEN", outcome, ...extra });

const ROWS: { label: string; event: AgentEvent }[] = [
  { label: "Pasted", event: answered(TASK, "saved") },
  { label: "Declined", event: answered(TASK, "declined") },
  { label: "Used a saved one", event: answered(TASK, "used", { kept: true }) },
  { label: "Used without asking", event: answered(TASK, "used", { kept: true, always: true, auto: true }) },
  { label: "Bot's chat: sent to a task elsewhere", event: answered(BOT_CHAT, "used", { kept: true, task: remote }) },
  { label: "Bot's chat: declined for a task", event: answered(BOT_CHAT, "declined", { task: remote }) },
  {
    label: "The task's own chat, on its machine",
    event: event(REMOTE_TASK, { type: "secret_requested", requestId: "r1", name: "GITHUB_TOKEN", reason: "Sign gh in", bot: true }),
  },
];

/// A card already switched to its paste field, as clicking Paste a new one leaves it.
function Pasting({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const button = [...(ref.current?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Paste a new one");
    button?.click();
  }, []);
  return <div ref={ref}>{children}</div>;
}

function Section({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 px-6">
      <div className="border-t border-border pt-4">
        <h2 className="text-ui font-medium">{title}</h2>
        {note && <p className="text-ui text-muted-foreground">{note}</p>}
      </div>
      {children}
    </section>
  );
}

/// Settings' two dialogs, the real one each time; `?dialog=add` or
/// `?dialog=replace` opens one on load for a screenshot.
function Dialogs() {
  const [open, setOpen] = useState(() => new URLSearchParams(location.search).get("dialog"));
  const machines = [
    { id: "local", name: "This Mac", icon: <MachineIcon server="local" /> },
    ...SERVERS.map((s) => ({ id: s.id, name: s.name, icon: <MachineIcon server={s.id} /> })),
  ];
  return (
    <div className="flex gap-2">
      <Button variant="secondary" size="sm" onClick={() => setOpen("add")}>
        Add secret
      </Button>
      <Button variant="secondary" size="sm" onClick={() => setOpen("replace")}>
        Replace NPM_TOKEN
      </Button>
      {open === "add" && <SecretDialog server="local" machines={machines} onClose={() => setOpen(null)} />}
      {open === "replace" && <SecretDialog server="local" secret={SAVED.local[1]} onClose={() => setOpen(null)} />}
    </div>
  );
}

/// Settings › Vault as its page draws it: the title row holding the tab's
/// header slot, over the page's 576px column.
function VaultPage() {
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  return (
    <div className="flex w-144 flex-col gap-4">
      <div className="flex h-8 items-center gap-2">
        <h1 className="text-lg font-medium tracking-[-0.01em]">Vault</h1>
        <div ref={setSlot} className="contents" />
      </div>
      <SettingsHeaderSlot.Provider value={slot}>
        <SecretsSettings />
      </SettingsHeaderSlot.Provider>
    </div>
  );
}

/// `?only=vault` draws Settings › Vault alone at the top left, for
/// screenshots beside its frames.
const ONLY_VAULT = new URLSearchParams(location.search).get("only") === "vault";

function Demo() {
  if (ONLY_VAULT) {
    return (
      <TooltipProvider>
        <div id="vault-page" className="w-fit p-8">
          <VaultPage />
        </div>
        <DemoThemeBar />
      </TooltipProvider>
    );
  }
  const base = { requestId: "q", url: "https://github.com/settings/tokens" };
  return (
    <TooltipProvider>
      <SecretPartiesContext value={parties}>
        <div className="mx-auto flex max-w-3xl flex-col gap-8 px-0 py-10 pb-28">
          <div className="flex flex-col gap-1 px-6">
            <h1 className="text-lg font-medium">Secrets</h1>
            <p className="text-ui text-muted-foreground">
              The real card, lines and Settings page. Answering waits as the server would and changes nothing else.
            </p>
          </div>

          <Section title="Beside a permission card" note="The real PermissionRequest first, then a first ask, as they would stack in a chat.">
            <div className="flex flex-col gap-4">
              <PermissionRequest
                description="Install wrangler in apps/upload-worker"
                argument="pnpm add -D wrangler"
                options={[
                  { id: "once", label: "Allow once", kind: "once", behavior: "allow" },
                  { id: "rule", label: "Always allow pnpm add", kind: "always_rule", behavior: "allow" },
                  { id: "deny", label: "Deny", kind: "deny", behavior: "deny" },
                ]}
                onRespond={() => {}}
              />
              <SecretRequest sessionId={TASK} {...base} name="CLOUDFLARE_API_TOKEN" reason="Deploy with wrangler" url="https://dash.cloudflare.com/profile/api-tokens" autoFocus={false} />
            </div>
          </Section>

          <Section title="Unlock vault" note="An agent asked while the machine's vault was locked after a restart. The passphrase here is correct horse; anything else is refused.">
            <VaultUnlockCard sessionId={LOCKED_TASK} names={["GITHUB_TOKEN"]} autoFocus={false} />
          </Section>

          <Section title="Saved behind a locked vault" note="The passphrase is correct horse. Five wrong ones start a wait, the button off and the line counting down.">
            <SecretRequest
              sessionId={LOCKED_TASK}
              {...base}
              name="DATABASE_URL"
              reason="Run the migration"
              savedNames={["DATABASE_URL"]}
              closest="DATABASE_URL"
              autoFocus={false}
            />
          </Section>

          <Section title="Use from another machine" note="CLOUDFLARE_API_TOKEN is saved on remotebox, not here: one tap sends it here sealed, kept in memory alone.">
            <SecretRequest sessionId={TASK} {...base} name="CLOUDFLARE_API_TOKEN" reason="Deploy the worker" autoFocus={false} />
          </Section>

          <Section title="First ask" note="Nothing saved on the machine. Asked in its own chat, so no name row: × sits beside the title.">
            <SecretRequest sessionId={TASK} {...base} name="GITHUB_TOKEN" reason="Sign gh in" autoFocus={false} />
          </Section>

          <Section title="Saved" note="GITHUB_TOKEN is saved, so one click; the arrow picks another saved one.">
            <SecretRequest
              sessionId={TASK}
              {...base}
              name="GITHUB_TOKEN"
              reason="Sign gh in"
              savedNames={["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY"]}
              closest="GITHUB_TOKEN"
              autoFocus={false}
            />
          </Section>

          <Section title="Paste a new one" note="After Paste a new one: the field, and Use saved to go back.">
            <Pasting>
              <SecretRequest
                sessionId={TASK}
                {...base}
                name="GITHUB_TOKEN"
                reason="Sign gh in"
                savedNames={["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY"]}
                closest="GITHUB_TOKEN"
                autoFocus={false}
              />
            </Pasting>
          </Section>

          <Section title="Eight saved" note="More than six saved, so the ⌄ dialog opens with a search.">
            <SecretRequest
              sessionId={TASK}
              {...base}
              name="GITHUB_TOKEN"
              reason="Sign gh in"
              savedNames={["AWS_ACCESS_KEY_ID", "CLOUDFLARE_API_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "SENTRY_AUTH_TOKEN", "STRIPE_SECRET_KEY"]}
              closest="GITHUB_TOKEN"
              autoFocus={false}
            />
          </Section>

          <Section title="Name mismatch" note="The agent asked for GH_TOKEN; GITHUB_TOKEN is the nearest saved. The agent gets it as GH_TOKEN.">
            <SecretRequest
              sessionId={TASK}
              {...base}
              name="GH_TOKEN"
              reason="Sign gh in"
              savedNames={["GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY"]}
              closest="GITHUB_TOKEN"
              autoFocus={false}
            />
          </Section>

          <Section title="Several in one card" note="dray secret request R2_ACCOUNT_ID R2_ACCESS_KEY_ID R2_SECRET_ACCESS_KEY R2_BUCKET --label 'Cloudflare R2': a field each, one Share. R2_BUCKET is saved, so its field offers it.">
            <SecretGroupRequest
              sessionId={TASK}
              asks={["R2_ACCOUNT_ID", "R2_ACCESS_KEY_ID", "R2_SECRET_ACCESS_KEY", "R2_BUCKET"].map((name) => ({
                type: "secret_requested" as const,
                requestId: `g-${name}`,
                name,
                label: "Cloudflare R2",
                reason: "Upload release builds",
                url: "https://dash.cloudflare.com/profile/api-tokens",
                group: "g",
                ...(name === "R2_BUCKET" ? { savedNames: ["R2_BUCKET", "NPM_TOKEN"], closest: "R2_BUCKET" } : {}),
              }))}
              autoFocus={false}
            />
          </Section>

          <Section title="Several, for a task on another machine" note="The several card in the bot's chat, asked by one of its tasks: the task and its machine above the title, and the values go to remotebox.">
            <SecretGroupRequest
              sessionId={BOT_CHAT}
              asks={["R2_ACCOUNT_ID", "R2_ACCESS_KEY_ID", "R2_SECRET_ACCESS_KEY"].map((name) => ({
                type: "secret_requested" as const,
                requestId: `rg-${name}`,
                name,
                label: "Cloudflare R2",
                reason: "Upload release builds",
                url: "https://dash.cloudflare.com/profile/api-tokens",
                group: "rg",
                task: { ...remote, requestId: `rg-${name}` },
              }))}
              autoFocus={false}
            />
          </Section>

          <Section title="Bot's card for a task on another machine" note="In the bot's chat, asked by one of its tasks, so the task is named above the title; the value goes to remotebox.">
            <SecretRequest
              sessionId={BOT_CHAT}
              requestId="q"
              name="CLOUDFLARE_API_TOKEN"
              reason="Deploy with wrangler"
              url="https://dash.cloudflare.com/profile/api-tokens"
              task={remote}
              autoFocus={false}
            />
          </Section>
          <Section title="Saved on the task's machine" note="remotebox has NPM_TOKEN saved, and the task looks there before the bot's machine: Use saved reads it on remotebox.">
            <SecretRequest
              sessionId={BOT_CHAT}
              requestId="q-there"
              name="NPM_TOKEN"
              reason="Publish the package"
              savedNames={["NPM_TOKEN"]}
              closest="NPM_TOKEN"
              task={{ ...remote, requestId: "r-there", savedThere: true }}
              autoFocus={false}
            />
          </Section>

          <Section title="Lines a closed card leaves" note="Same size as Started a new task; chips open their chat.">
            <div className="flex flex-col gap-4">
              {ROWS.map((r) => (
                <div key={r.event.id} className="flex flex-col gap-1">
                  <span className="text-[11px] tracking-wide text-muted-foreground/70 uppercase">{r.label}</span>
                  <EventRow event={r.event} resultByCallId={new Map()} />
                </div>
              ))}
            </div>
          </Section>

          <Section title="Settings → Vault" note="A card per machine: This Mac's vault is the Keychain's, remotebox's is locked (correct horse), boat-dray's has no passphrase yet. Each ⋯ holds what its vault can do.">
            <div id="vault-page" className="rounded-xl bg-background p-6">
              <VaultPage />
            </div>
          </Section>
          <Section title="Add and replace dialogs" note="Add picks the machine; Replace keeps the name and machine fixed.">
            <Dialogs />
          </Section>
        </div>
        <DemoThemeBar />
      </SecretPartiesContext>
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
