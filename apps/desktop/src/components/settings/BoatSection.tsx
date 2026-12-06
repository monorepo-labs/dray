import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, ChevronDown, Copy } from "lucide-react";
import { useCallback, useEffect, useState, type FormEvent } from "react";

import { BoatIcon, FolderIcon } from "@/components/DrayIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { useCopied } from "@/hooks/useCopied";
import { refreshBoatAccount } from "@/lib/byoBoat";
import { githubSlug } from "@/lib/cloud";
import { serverName, useServers } from "@/lib/servers";
import { invoke, LOCAL, type ServerId } from "@/lib/transport";
import type { BaseLogins, BaseSignIn, BoatAccount, BoatBase, Project } from "@/types/events";

/// Bring your own Boat (#1861): a server's Boat key, and each project's base
/// on that account. The key lives on the server picked here — This Mac, or a
/// VPS a bot runs on — and never leaves it.
export default function BoatSection({ projects }: { projects: Project[] }) {
  const servers = useServers().filter((s) => !s.cloud && !s.via && s.status === "connected");
  const [server, setServer] = useState<ServerId>(LOCAL);
  const [account, setAccount] = useState<BoatAccount | null>(null);
  const [bases, setBases] = useState<BoatBase[]>([]);
  const [error, setError] = useState<string | null>(null);

  const read = useCallback(async () => {
    const next = await invoke<BoatAccount>("boat_account", {}, server).catch(() => null);
    setAccount(next);
    if (server === LOCAL) void refreshBoatAccount();
    if (next?.connected) setBases(await invoke<BoatBase[]>("boat_bases", {}, server).catch(() => []));
    else setBases([]);
  }, [server]);

  useEffect(() => {
    setAccount(null);
    void read();
  }, [read]);

  // A base being saved moves on at Boat, so it is read again until it lands.
  const saving = bases.some((b) => b.status === "saving");
  useEffect(() => {
    if (!saving) return;
    const timer = setInterval(() => void read(), 5000);
    return () => clearInterval(timer);
  }, [saving, read]);

  const act = (work: () => Promise<unknown>) => {
    setError(null);
    return work()
      .catch((e) => setError(String(e)))
      .then(() => read());
  };

  const repos = [
    ...new Set([
      ...projects.map((p) => githubSlug(p.remote)).filter((s): s is string => !!s),
      ...bases.map((b) => b.repo),
    ]),
  ].sort((a, b) => a.localeCompare(b));

  const picker =
    servers.length > 0 ? (
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="sm" className="gap-1 text-ui">
            {serverName(server)}
            <ChevronDown className="size-3.5" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {[LOCAL, ...servers.map((s) => s.id)].map((id) => (
            <DropdownMenuItem key={id} onSelect={() => setServer(id)} className="gap-2 text-ui">
              <span className="flex-1">{serverName(id)}</span>
              {id === server && <Check className="size-3.5" />}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    ) : undefined;

  return (
    <SettingsSection icon={<BoatIcon />} title="Boat" action={picker}>
      <SettingsCard>
        <AccountRow account={account} onConnect={(key) => act(() => invoke("boat_connect", { key }, server))} onRemove={() => act(() => invoke("boat_disconnect", {}, server))} />
        {account?.connected &&
          repos.map((repo) => (
            <BaseRow
              key={repo}
              server={server}
              repo={repo}
              base={bases.find((b) => b.repo.toLowerCase() === repo.toLowerCase()) ?? null}
              act={act}
            />
          ))}
      </SettingsCard>
      {error && <p className="px-1 pt-1 text-xs text-destructive">{error}</p>}
    </SettingsSection>
  );
}

function AccountRow({
  account,
  onConnect,
  onRemove,
}: {
  account: BoatAccount | null;
  onConnect: (key: string) => Promise<unknown>;
  onRemove: () => Promise<unknown>;
}) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!key.trim()) return;
    setBusy(true);
    void onConnect(key).finally(() => {
      setBusy(false);
      setKey("");
    });
  };
  return (
    <CardRow
      icon={
        <IconTile dim={!account?.connected}>
          <BoatIcon />
        </IconTile>
      }
      title="Account"
      detail={account?.error ? <span className="text-destructive">{account.error}</span> : account?.login}
      dim={!account?.connected}
    >
      {account === null ? (
        <Spinner />
      ) : account.connected ? (
        <Button variant="secondary" size="sm" onClick={() => void onRemove()}>
          Remove
        </Button>
      ) : (
        <form onSubmit={submit} className="flex items-center gap-2">
          <Input
            type="password"
            autoComplete="off"
            placeholder="API key"
            aria-label="Boat API key"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            className="h-8 w-56"
          />
          <Button type="submit" size="sm" disabled={busy || !key.trim()}>
            {busy ? <Spinner /> : "Connect"}
          </Button>
        </form>
      )}
    </CardRow>
  );
}

const STATUS: Record<BoatBase["status"], string> = {
  open: "Open",
  saving: "Saving",
  ready: "Ready",
  failed: "Failed",
};

const AGENTS = [
  { id: "claude", label: "Claude", has: (l: BaseLogins) => l.claude },
  { id: "codex", label: "Codex", has: (l: BaseLogins) => l.codex },
  { id: "gh", label: "GitHub", has: (l: BaseLogins) => l.github },
] as const;

type Agent = (typeof AGENTS)[number]["id"];

function BaseRow({
  server,
  repo,
  base,
  act,
}: {
  server: ServerId;
  repo: string;
  base: BoatBase | null;
  act: (work: () => Promise<unknown>) => Promise<unknown>;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const [logins, setLogins] = useState<BaseLogins | null>(null);
  const [signing, setSigning] = useState<Agent | null>(null);
  const open = base?.status === "open" && !!base.sandbox;

  const readLogins = useCallback(() => {
    if (!open) return;
    void invoke<BaseLogins>("boat_base_logins", { repo }, server)
      .then(setLogins)
      .catch(() => {});
  }, [open, repo, server]);

  useEffect(() => {
    setLogins(null);
    readLogins();
  }, [readLogins]);

  // Set up runs on the base in the background; its end is read off the base.
  useEffect(() => {
    if (logins?.setup !== "running") return;
    const timer = setInterval(readLogins, 5000);
    return () => clearInterval(timer);
  }, [logins?.setup, readLogins]);

  const run = (label: string, cmd: string) => {
    setBusy(label);
    void act(() => invoke(cmd, { repo }, server)).finally(() => {
      setBusy(null);
      readLogins();
    });
  };

  const button = (label: string, cmd: string, variant: "default" | "secondary" = "secondary") => (
    <Button variant={variant} size="sm" disabled={!!busy} onClick={() => run(label, cmd)}>
      {busy === label ? <Spinner /> : label}
    </Button>
  );

  const setupLabel = logins?.setup === "done" ? "Set up" : logins?.setup === "failed" ? "Set up failed" : null;

  return (
    <CardRow
      icon={
        <IconTile dim={!base}>
          <FolderIcon />
        </IconTile>
      }
      title={repo}
      dim={!base}
      below={
        open && (
          <div className="flex flex-wrap items-center gap-2">
            {AGENTS.map((agent) => (
              <Button key={agent.id} variant="secondary" size="sm" disabled={!!busy || !logins} onClick={() => setSigning(agent.id)}>
                {logins && agent.has(logins) && <Check />}
                {agent.label}
              </Button>
            ))}
            {logins?.setup === "running" ? (
              <Button variant="secondary" size="sm" disabled>
                <Spinner />
              </Button>
            ) : (
              button("Set up", "boat_base_setup")
            )}
          </div>
        )
      }
      detail={
        base && (
          <span className={base.error ? "text-destructive" : undefined}>
            {base.error ?? [STATUS[base.status], open && setupLabel].filter(Boolean).join(" · ")}
          </span>
        )
      }
    >
      {base?.status === "saving" ? (
        <Spinner />
      ) : open ? (
        <>
          {button("Save", "boat_base_save", "default")}
          {button("Close", "boat_base_close")}
        </>
      ) : (
        <>
          {button(base?.status === "ready" ? "Edit" : "Open", "boat_base_open", base ? "secondary" : "default")}
          {base && button("Delete", "boat_base_delete")}
        </>
      )}
      {signing && (
        <SignInDialog
          server={server}
          repo={repo}
          agent={signing}
          onClose={() => {
            setSigning(null);
            readLogins();
          }}
        />
      )}
    </CardRow>
  );
}

/// One agent's sign-in on the base: its page, its code where it shows one,
/// and for Claude the code its page gives back. Done once the base says so.
function SignInDialog({ server, repo, agent, onClose }: { server: ServerId; repo: string; agent: Agent; onClose: () => void }) {
  const label = AGENTS.find((a) => a.id === agent)!.label;
  const [start, setStart] = useState<BaseSignIn | null>(null);
  const [state, setState] = useState<"starting" | "waiting" | "done" | "failed">("starting");
  const [error, setError] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [sent, setSent] = useState(false);
  const [copied, copy] = useCopied();

  useEffect(() => {
    let live = true;
    invoke<BaseSignIn>("boat_base_sign_in", { repo, agent }, server)
      .then((s) => {
        if (!live) return;
        setStart(s);
        setState("waiting");
      })
      .catch((e) => {
        if (!live) return;
        setError(String(e));
        setState("failed");
      });
    return () => {
      live = false;
    };
  }, [server, repo, agent]);

  useEffect(() => {
    if (state !== "waiting") return;
    const timer = setInterval(() => {
      void invoke<string>("boat_base_sign_in_state", { repo, agent }, server)
        .then((s) => {
          if (s === "done") setState("done");
          if (s === "failed") setState("failed");
        })
        .catch(() => {});
    }, 3000);
    return () => clearInterval(timer);
  }, [state, server, repo, agent]);

  useEffect(() => {
    if (state !== "done") return;
    const timer = setTimeout(onClose, 800);
    return () => clearTimeout(timer);
  }, [state, onClose]);

  const sendCode = (e: FormEvent) => {
    e.preventDefault();
    if (!code.trim()) return;
    setSent(true);
    invoke("boat_base_sign_in_code", { repo, code }, server).catch((err) => {
      setSent(false);
      setError(String(err));
    });
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{label}</DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-4">
          {state === "starting" && <Spinner />}
          {start && state === "waiting" && (
            <>
              {start.code && (
                <div className="flex items-center gap-2">
                  <code className="flex-1 rounded-lg bg-muted px-3 py-2 font-mono text-lg tracking-widest">{start.code}</code>
                  <Button variant="secondary" size="icon-sm" aria-label="Copy code" onClick={() => copy(start.code!)}>
                    {copied ? <Check /> : <Copy />}
                  </Button>
                </div>
              )}
              <Button onClick={() => void openUrl(start.url).catch(console.error)}>Open</Button>
              {agent === "claude" && (
                <form onSubmit={sendCode} className="flex items-center gap-2">
                  <Input
                    autoComplete="off"
                    placeholder="Code"
                    aria-label="Code"
                    value={code}
                    onChange={(e) => setCode(e.target.value)}
                    disabled={sent}
                    className="h-8 flex-1"
                  />
                  <Button type="submit" size="sm" disabled={sent || !code.trim()}>
                    {sent ? <Spinner /> : "Done"}
                  </Button>
                </form>
              )}
            </>
          )}
          {state === "done" && (
            <p className="flex items-center gap-2 text-ui">
              <Check className="size-4" />
              Signed in
            </p>
          )}
          {state === "failed" && <p className="text-ui text-destructive">{error ?? "Sign-in failed"}</p>}
        </div>
      </DialogContent>
    </Dialog>
  );
}
