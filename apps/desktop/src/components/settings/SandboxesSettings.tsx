import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowUpFromLine, ArrowUpRight, Check, ChevronDown, ChevronLeft, ChevronRight, ClipboardList, Copy, Eye, EyeOff, Lock, Minimize2, MoreHorizontal, Plug, Plus, Repeat, Search, Trash2 } from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";

import AgentIcon from "@/components/AgentIcon";
import { CheckIcon, FolderIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import SandboxIcon from "@/components/SandboxIcon";
import { TerminalPane } from "@/components/TerminalPane";
import AddAgentMenu, { MORE_AGENTS, moreAgentsOn } from "@/components/settings/AddAgentMenu";
import { AppRow, Field, Heading, MachineSizeRow, MASK, PasteEnv } from "@/components/settings/CloudSettings";
import { useOwnSettingsTitle } from "@/components/settings/headerAction";
import { PluginMarket } from "@/components/settings/PluginMarket";
import { keyReady, NO_KEY, SignInChoice, useSignInChoices, type KeyPick } from "@/components/settings/SignInMethod";
import { KindIcon, LaptopIcon } from "@/components/settings/ServerIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { FailureLine, ServerUpdateLine } from "@/components/ServerUpdateLine";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { useCopied } from "@/hooks/useCopied";
import { SANDBOX_PLUGIN_PROMPT } from "@/lib/copyPrompts";
import {
  pluginOf,
  providerLabel,
  providerOf,
  useSandboxProviders,
  addSandbox,
  refreshSandboxes,
  sandboxApi,
  sandboxNames,
  useSandboxAccounts,
  useSandboxesRead,
  type SandboxId,
  type SandboxProvider,
  boatKeyServer,
  boatServer,
  autoLabel,
  autoToLocal,
  autoToUtc,
  clockTime,
  DAYS,
  agentsBehind,
  offersHomeAgents,
  drayBehind,
  latestDray,
  machineHere,
  refreshBoatAccount,
  refreshBoatSizes,
  setBoatServer,
  signedInDetail,
  type BoatAgent,
} from "@/lib/byoBoat";
import { carryAgent } from "@/lib/acpAgents";
import { githubSlug } from "@/lib/cloud";
import { newTerminal, type TermTab } from "@/lib/terminal";
import type { BaseFix } from "@/lib/baseFix";
import { detectSetup, typedOverSaved, withDetected, type CloudApp, type EnvEdit, type ProjectSave } from "@/lib/cloudAccount";
import { keepCaret } from "@/lib/secretKeys";
import { serverName, useServers } from "@/lib/servers";
import { olderThan, ServerTooOld, SINCE } from "@/lib/serverUpdate";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type {
  AcpAgent,
  AcpSignIn,
  AutoRebuild,
  BoatAccount,
  BoatBase,
  BoatHome,
  BoatSizes,
  BuildStep,
  Every,
  GithubRepo,
  Project,
  SignedIn,
  SignInProgress,
  SignIns,
  UpdateChannel,
} from "@/types/events";

/// The account a block of the page, and every dialog it opens, is about.
const SandboxContext = createContext<SandboxId>("boat");

function useSandbox() {
  const id = useContext(SandboxContext);
  const provider = providerOf(id);
  return { id, provider, api: sandboxApi(id), label: providerLabel(provider) };
}

/// The Add sandbox menu's first row. The row itself copies, and stays open to
/// say so: a separate button inside a menu is one the arrow keys never reach.
function PluginPromptItem() {
  const [copied, copy] = useCopied();
  return (
    <DropdownMenuItem
      className="gap-2 whitespace-nowrap text-ui [&>svg]:size-3.5"
      onSelect={(e) => {
        e.preventDefault();
        void copy(SANDBOX_PLUGIN_PROMPT);
      }}
    >
      <Plug />
      Plug in any sandbox
      <span className="ml-auto flex items-center gap-1 pl-4 text-muted-foreground [&>svg]:size-3.5">
        {copied ? <Check /> : <Copy />}
        {copied ? "Copied" : "Copy prompt"}
      </span>
    </DropdownMenuItem>
  );
}

/// The same prompt as the last row of the providers' list, under the ones
/// a reader might connect.
function PluginPromptRow() {
  const [copied, copy] = useCopied();
  return (
    <CardRow
      icon={
        <IconTile>
          <Plug />
        </IconTile>
      }
      title="Plug in any sandbox"
    >
      <Button size="sm" onClick={() => void copy(SANDBOX_PLUGIN_PROMPT)}>
        {copied ? <Check /> : <Copy />}
        {copied ? "Copied" : "Copy prompt"}
      </Button>
    </CardRow>
  );
}

/// Where a repo's base is edited or watched: on which account, and which repo.
type At = { account: SandboxId; repo: string };

/// Settings › Sandboxes (#1861): each sandbox account the reader brings —
/// Boat, Instabox, Agent37, E2B, several on one provider where they have
/// several — with its sign-ins and each project's base, on the server holding
/// its key. Until one is connected Boat draws its block and the rest a row
/// each under it in the same list; after, each account draws its own and Add
/// sandbox connects another. Paper: "Cloud for bots, Sandboxes", S1 to S8.
export default function SandboxesSettings({
  projects,
  channel,
  onFix,
}: {
  projects: Project[];
  channel: UpdateChannel;
  /// Starts a task that mends a base for one of its failed apps.
  onFix?: (fix: BaseFix) => Promise<void>;
}) {
  const accounts = useSandboxAccounts();
  const read = useSandboxesRead();
  const providers = useSandboxProviders();
  // A server picked here for an account, ahead of the one found holding it.
  const [picked, setPicked] = useState<Record<SandboxId, ServerId>>({});
  const [editing, setEditing] = useState<At | null>(null);
  const [watching, setWatching] = useState<At | null>(null);
  const [adding, setAdding] = useState<SandboxProvider | null>(null);
  useOwnSettingsTitle(true);
  const serverOf = (id: SandboxId) => picked[id] ?? accounts.find((a) => a.id === id)?.key ?? boatServer(id);
  const onServer = (id: SandboxId) => (next: ServerId) => {
    setBoatServer(next, id);
    setPicked((all) => ({ ...all, [id]: next }));
  };
  if (editing) {
    return (
      <SandboxContext.Provider value={editing.account}>
        <BasePage
          server={serverOf(editing.account)}
          repo={editing.repo}
          checkout={projects.find((p) => sameRepo(githubSlug(p.remote) ?? "", editing.repo)) ?? null}
          onFix={onFix}
          onBack={() => setEditing(null)}
          onBuilding={() => {
            setWatching(editing);
            setEditing(null);
          }}
        />
      </SandboxContext.Provider>
    );
  }
  const names = sandboxNames(accounts);
  const shown: SandboxId[] = accounts.length ? accounts.map((a) => a.id) : ["boat"];
  const more = accounts.length || !read ? [] : providers.filter((p) => p !== "boat");
  return (
    <>
      <div className="flex flex-col gap-1">
        <div className="flex items-center gap-2">
          <h1 className="flex-1 text-lg font-medium tracking-[-0.01em]">Sandboxes</h1>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="sm">
                <Plus />
                Add sandbox
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-auto min-w-44">
              <PluginPromptItem />
              <DropdownMenuSeparator />
              {providers.map((p) => (
                <DropdownMenuItem key={p} className="gap-2 text-ui [&>svg]:size-3.5" onSelect={() => setAdding(p)}>
                  <SandboxIcon provider={p} />
                  {providerLabel(p)}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
        <p className="text-ui text-muted-foreground">Run tasks in the cloud, so they keep going while your Mac is off.</p>
      </div>
      {shown.map((id) => (
        <SandboxContext.Provider key={id} value={id}>
          <Overview
            more={
              more.length > 0 && (
                <>
                  {more.map((p) => (
                    <SandboxContext.Provider key={p} value={p}>
                      <ConnectRow server={serverOf(p)} onServer={onServer(p)} />
                    </SandboxContext.Provider>
                  ))}
                  <PluginPromptRow />
                </>
              )
            }
            server={serverOf(id)}
            name={names[id] ?? providerLabel(providerOf(id))}
            onServer={onServer(id)}
            projects={projects}
            channel={channel}
            watching={watching?.account === id ? watching.repo : null}
            onWatch={(repo) => setWatching(repo ? { account: id, repo } : null)}
            onEdit={(repo) => setEditing({ account: id, repo })}
          />
        </SandboxContext.Provider>
      ))}
      <PluginMarket onConnect={setAdding} />
      {adding && (
        <SandboxContext.Provider value={adding}>
          <ConnectDialog
            open
            add
            server={LOCAL}
            onClose={() => setAdding(null)}
            onConnected={(next, id) => {
              onServer(id)(next);
              setAdding(null);
            }}
          />
        </SandboxContext.Provider>
      )}
    </>
  );
}

/// A provider not connected yet: its row and Connect, as Boat's own.
function ConnectRow({ server, onServer }: { server: ServerId; onServer: (server: ServerId) => void }) {
  const { provider, label } = useSandbox();
  const [connecting, setConnecting] = useState(false);
  return (
    <>
      <CardRow icon={<IconTile><SandboxIcon provider={provider} /></IconTile>} title={label}>
        <Button size="sm" onClick={() => setConnecting(true)}>
          Connect
        </Button>
      </CardRow>
      <ConnectDialog
        open={connecting}
        server={server}
        onClose={() => setConnecting(false)}
        onConnected={(next) => {
          setConnecting(false);
          onServer(next);
          void refreshSandboxes();
        }}
      />
    </>
  );
}

function Overview({
  more,
  server,
  name,
  onServer,
  projects,
  channel,
  watching,
  onWatch,
  onEdit,
}: {
  /// The providers not connected yet, listed under this one until any is.
  more?: ReactNode;
  server: ServerId;
  /// The account's own name: its org, or who the key is.
  name: string;
  onServer: (server: ServerId) => void;
  projects: Project[];
  channel: UpdateChannel;
  watching: string | null;
  onWatch: (repo: string | null) => void;
  onEdit: (repo: string) => void;
}) {
  const { id, provider, api, label } = useSandbox();
  const [account, setAccount] = useState<BoatAccount | null>(null);
  const [signIns, setSignIns] = useState<SignIns | null>(null);
  const [bases, setBases] = useState<BoatBase[]>([]);
  const [home, setHome] = useState<BoatHome | null>(null);
  // The newest Dray on the app's channel, which a base's is measured by.
  const [latest, setLatest] = useState<string | null>(null);
  const [sizes, setSizes] = useState<BoatSizes | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [signing, setSigning] = useState<BoatAgent | null>(null);
  // Agents added on the key's server, each signed in on the sign-ins sandbox
  // through its own terminal sign-in.
  const [acpAgents, setAcpAgents] = useState<AcpAgent[]>([]);
  const [signingAcp, setSigningAcp] = useState<AcpAgent | null>(null);
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState<unknown>(null);
  // Older than the provider, by its release or by its answer: asked to
  // update, and read again once it comes back on another release.
  const release = useServers().find((s) => s.id === server)?.release;
  const [refused, setRefused] = useState(false);
  const tooOld = refused || olderThan({ id: server, release: release ?? null }, since(id));
  const upkeep = !olderThan({ id: server, release: release ?? null }, SINCE.boatUpkeep);
  const agentUpkeep = !olderThan({ id: server, release: release ?? null }, SINCE.agentUpkeep);
  // The base whose agents were just checked and are all current.
  const [current, setCurrent] = useState<string | null>(null);

  const follow = useRef(onServer);
  follow.current = onServer;
  const read = useCallback(async () => {
    const next = await api.account(server).catch((e) => {
      setRefused(e instanceof ServerTooOld);
      return null;
    });
    if (next) setRefused(false);
    // No key here but one on another server: show that one, as the composer
    // starts its tasks there. A removed key leaves the list here too.
    if (next && !next.connected && (await refreshBoatAccount(id)).connected && boatKeyServer(id) !== server) {
      follow.current(boatKeyServer(id));
      return;
    }
    setAccount(next);
    if (!next?.connected) return;
    setSignIns(await api.signIns(server).catch(() => null));
    setAcpAgents(await invoke<AcpAgent[]>("acp_agents", {}, server).catch(() => []));
    setBases(await api.bases(server).catch(() => []));
    setHome(await api.home(server).catch(() => null));
    setSizes(await api.sizes(server).catch(() => null));
  }, [server, id, api]);
  useEffect(() => void read(), [read, release]);

  useEffect(() => {
    let live = true;
    void latestDray(channel).then((v) => live && setLatest(v));
    return () => {
      live = false;
    };
  }, [channel]);

  // A build this page did not start (the CLI, an agent, an auto rebuild)
  // is news from the server; the rest of the page stays as it was read.
  useBasesChanged(server, () => {
    if (account?.connected) void api.bases(server).then(setBases, () => {});
  });

  // A build moves on at the provider; its row and dialog follow it.
  const building = bases.some((b) => b.status === "building") || !!home?.updating;
  // An auto rebuild starts on the server unasked, so a page with one set
  // looks again now and then to catch it.
  const scheduled = bases.some((b) => !!b.auto);
  useEffect(() => {
    if (!building && !scheduled) return;
    const timer = setInterval(() => void read(), building ? 2000 : 30_000);
    return () => clearInterval(timer);
  }, [building, scheduled, read]);

  const act = (work: Promise<unknown>) => {
    setError(null);
    return work.catch(setError).then(() => read());
  };
  const pickSize = (size: string) => {
    setSizes((now) => now && { ...now, picked: size });
    setError(null);
    void api
      .setSize(server, size)
      .then(() => refreshBoatSizes(id))
      .catch(setError);
  };

  // GitHub's own casing is kept: the base clones to `~/dray/<name>`, where a
  // task's clone looks for it under that same spelling.
  const repos: string[] = [];
  for (const slug of [...projects.map((p) => githubSlug(p.remote)), ...bases.map((b) => b.repo)]) {
    if (slug && !repos.some((r) => sameRepo(r, slug))) repos.push(slug);
  }
  repos.sort((a, b) => repoName(a).localeCompare(repoName(b)));
  const baseOf = (repo: string) => bases.find((b) => sameRepo(b.repo, repo));
  const added = MORE_AGENTS.filter((a) => signIns?.added?.includes(a.id)).sort(
    (a, b) => (signIns?.added ?? []).indexOf(a.id) - (signIns?.added ?? []).indexOf(b.id),
  );
  const addable = moreAgentsOn({ id: server, release: release ?? null }).filter((a) => !added.includes(a));
  const missing = basesNeed(signIns);
  const firstUnset = repos.find((r) => (baseOf(r)?.status ?? "setup") === "setup");
  // Update Dray, per base and on the sign-ins sandbox new bases fork from.
  const offerUpdate = (base: BoatBase | undefined) =>
    upkeep &&
    !!base &&
    (!!base.snapshot || !!base.kept) &&
    base.status !== "building" &&
    (drayBehind(base.dray, latest) || agentsBehind(base));
  const behindBases = bases.filter(offerUpdate);
  const homeBehind = !!home?.exists && !home.updating && drayBehind(home.dray, latest);
  const homeAgentsDue = offersHomeAgents(home);
  const updateBase = (base: BoatBase) =>
    latest && drayBehind(base.dray, latest)
      ? act(api.updateDray(server, base.repo, channel, latest))
      : act(api.updateAgents(server, base.repo));
  const updateHome = () =>
    latest && homeBehind ? act(api.updateHomeDray(server, channel, latest)) : act(api.updateHomeAgents(server));
  const updateAll = () => {
    for (const base of behindBases) void updateBase(base);
    if (homeBehind || homeAgentsDue) void updateHome();
  };
  // Asked for from the menu: with nothing behind no job starts, so the row
  // says it looked.
  const updateAgents = (repo: string) =>
    act(
      api.updateAgents(server, repo).then((base) => {
        if (base.status === "building") return;
        setCurrent(repo);
        setTimeout(() => setCurrent((now) => (now === repo ? null : now)), 4000);
      }),
    );
  const watched = watching ? baseOf(watching) : undefined;

  return (
    <>
      <SettingsCard>
        {tooOld ? (
          <CardRow
            icon={<IconTile><SandboxIcon provider={provider} /></IconTile>}
            title={label}
            below={<ServerUpdateLine server={server} />}
          >
            <Button size="sm" onClick={() => setConnecting(true)}>
              Connect
            </Button>
          </CardRow>
        ) : account === null ? (
          <CardRow icon={<IconTile><SandboxIcon provider={provider} /></IconTile>} title={label}>
            <Spinner />
          </CardRow>
        ) : account.connected ? (
          <CardRow
            icon={
              <IconTile status={account.error ? "disconnected" : "connected"}>
                <SandboxIcon provider={provider} />
              </IconTile>
            }
            title={name}
            detail={
              account.error ? (
                <span className="text-destructive">{account.error}</span>
              ) : (
                [name !== label && label, account.login !== name && account.login, `key on ${serverName(server)}`]
                  .filter(Boolean)
                  .join(" · ")
              )
            }
          >
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon-sm" aria-label={name}>
                  <MoreHorizontal />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuItem className="text-ui" onSelect={() => setConnecting(true)}>
                  Replace key
                </DropdownMenuItem>
                <DropdownMenuItem className="text-ui" onSelect={() => void act(api.disconnect(server))}>
                  Remove
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </CardRow>
        ) : (
          <CardRow icon={<IconTile><SandboxIcon provider={provider} /></IconTile>} title={label}>
            <Button size="sm" onClick={() => setConnecting(true)}>
              Connect
            </Button>
          </CardRow>
        )}
        {account?.connected && !tooOld && !!sizes?.sizes.length && (
          <MachineSizeRow title="Default size" sizes={sizes.sizes} current={sizes.picked} onPick={pickSize} />
        )}
        {more}
      </SettingsCard>

      {account?.connected && !tooOld && (
        <>
          <SettingsSection
            title="Sign-ins"
            action={
              <>
                {home?.updating ? (
                  <Spinner className="size-4" />
                ) : (
                  (homeBehind || homeAgentsDue) && (
                    <UpdateChip label={homeBehind && latest ? latest : UPDATE_AGENTS} onClick={() => void updateHome()} />
                  )
                )}
                <AddAgentMenu agents={addable} onPick={setSigning} />
              </>
            }
          >
            <SettingsCard>
              {[...BASE_AGENTS, ...added].map((agent) => {
                const done = signIns?.[agent.id === "gh" ? "github" : agent.id] ?? null;
                return (
                  <CardRow
                    key={agent.id}
                    icon={<IconTile>{agent.icon}</IconTile>}
                    title={agent.label}
                    detail={signedInDetail(done)}
                  >
                    <Button variant="outline" size="sm" onClick={() => setSigning(agent.id)}>
                      {done ? "Change" : "Sign in"}
                    </Button>
                  </CardRow>
                );
              })}
              {acpAgents.map((agent) => {
                const done = signIns?.acp?.[agent.id] ?? null;
                return (
                  <CardRow
                    key={`acp:${agent.id}`}
                    icon={
                      <IconTile>
                        <AgentIcon harness={`acp:${agent.id}`} className="size-4" />
                      </IconTile>
                    }
                    title={agent.label}
                    detail={signedInDetail(done)}
                  >
                    <Button variant="outline" size="sm" onClick={() => setSigningAcp(agent)}>
                      {done ? "Change" : "Sign in"}
                    </Button>
                  </CardRow>
                );
              })}
            </SettingsCard>
          </SettingsSection>

          <SettingsSection
            title="Project bases"
            action={behindBases.length >= 2 && <UpdateChip label="Update all" onClick={updateAll} />}
          >
            <div className="-mt-1 flex flex-col gap-1 px-1 pb-2 text-xs text-muted-foreground">
              <p>A sandbox with your project built and env set. Each task forks from it, so it starts fast and its builds and tests work.</p>
              {missing && (
                <p className="flex items-center gap-1">
                  <Lock className="size-3 shrink-0" />
                  {missing}
                </p>
              )}
            </div>
            <SettingsCard>
              {repos.map((repo) => {
                const base = baseOf(repo);
                return (
                  <BaseRow
                    key={repo}
                    name={projectName(projects, repo)}
                    base={base ?? null}
                    locked={!!missing}
                    primary={!missing && repo === firstUnset}
                    update={offerUpdate(base) ? (drayBehind(base?.dray, latest) ? latest : UPDATE_AGENTS) : null}
                    upkeep={upkeep}
                    agentUpkeep={agentUpkeep}
                    current={current === repo}
                    onEdit={() => onEdit(repo)}
                    onWatch={() => onWatch(repo)}
                    onRebuild={() => {
                      onWatch(repo);
                      void act(api.build(server, repo, true));
                    }}
                    onUpdate={() => base && void updateBase(base)}
                    onUpdateAgents={() => void updateAgents(repo)}
                    onAuto={(local) => {
                      const auto = local && autoToUtc(local);
                      setBases((all) => all.map((b) => (sameRepo(b.repo, repo) ? { ...b, auto } : b)));
                      void act(api.setAuto(server, repo, auto));
                    }}
                  />
                );
              })}
              <button
                type="button"
                disabled={!!missing}
                onClick={() => setPicking(true)}
                className="cursor-pointer rounded-xl text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50 enabled:hover:bg-(--veil-raised) disabled:cursor-default"
              >
                <CardRow
                  icon={
                    <IconTile dim={!!missing}>
                      <GitHubIcon />
                    </IconTile>
                  }
                  title="Add from GitHub"
                  dim={!!missing}
                />
              </button>
            </SettingsCard>
          </SettingsSection>
        </>
      )}

      <FailureLine error={error ?? home?.error} className="px-1" />

      <ConnectDialog
        open={connecting}
        server={server}
        onClose={() => setConnecting(false)}
        onConnected={(next) => {
          setConnecting(false);
          onServer(next);
          void read();
          void refreshSandboxes();
        }}
      />
      {signing && (
        <SignInDialog
          server={server}
          agent={signing}
          onClose={() => {
            setSigning(null);
            void read();
          }}
        />
      )}
      {signingAcp && (
        <AcpSignInDialog
          server={server}
          agent={signingAcp}
          onClose={() => {
            setSigningAcp(null);
            void read();
          }}
        />
      )}
      {picking && (
        <RepoDialog
          server={server}
          bases={bases}
          onClose={() => setPicking(false)}
          onPick={(repo) => {
            setPicking(false);
            onEdit(repo);
          }}
        />
      )}
      {watched && (watched.status === "building" || watched.status === "failed") && (
        <BuildDialog
          server={server}
          base={watched}
          name={projectName(projects, watched.repo)}
          onCancel={() => void act(api.cancel(server, watched.repo)).then(() => onWatch(null))}
          onClose={() => onWatch(null)}
        />
      )}
    </>
  );
}

type AgentLook = { id: BoatAgent; label: string; icon: ReactNode };

const BASE_AGENTS: AgentLook[] = [
  { id: "claude", label: "Claude", icon: <AgentIcon harness="claude_code" brand className="size-4" /> },
  { id: "codex", label: "Codex", icon: <AgentIcon harness="codex" brand className="size-4" /> },
  { id: "gh", label: "GitHub", icon: <GitHubIcon className="size-4" /> },
];

const lookOf = (agent: BoatAgent) => [...BASE_AGENTS, ...MORE_AGENTS].find((a) => a.id === agent) ?? BASE_AGENTS[0];

/// What a base still waits on, in a line, or null once GitHub and an agent
/// are signed in ("connect gh and at least one agent").
function basesNeed(signIns: SignIns | null): string | null {
  const agents: (SignedIn | null | undefined)[] = signIns
    ? [signIns.claude, signIns.codex, signIns.grok, signIns.fx, signIns.pi, signIns.omp, signIns.opencode, signIns.antigravity, ...Object.values(signIns.acp ?? {})]
    : [];
  const agent = agents.some(Boolean);
  const github = !!signIns?.github;
  if (github && agent) return null;
  if (!github && !agent) return "Sign in to GitHub and an agent to set up a base.";
  return github ? "Sign in to an agent to set up a base." : "Sign in to GitHub to set up a base.";
}

const repoName = (repo: string) => repo.split("/").pop() ?? repo;

const sameRepo = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/// A base's name: its checkout's, where the reader has one, as Projects shows it.
const projectName = (projects: Project[], repo: string) =>
  projects.find((p) => sameRepo(githubSlug(p.remote) ?? "", repo))?.name ?? repoName(repo);

const shortDate = (at: string) => new Date(at).toLocaleDateString(undefined, { month: "short", day: "numeric" });

function BaseRow({
  name,
  base,
  locked,
  primary,
  update,
  upkeep,
  agentUpkeep,
  current,
  onEdit,
  onWatch,
  onRebuild,
  onUpdate,
  onUpdateAgents,
  onAuto,
}: {
  name: string;
  base: BoatBase | null;
  /// GitHub or an agent not signed in yet: a new base can't be set up.
  locked: boolean;
  primary: boolean;
  /// The Update chip's label where Dray or an agent on this base is behind:
  /// the newer Dray, else Update agents.
  update: string | null;
  /// The server answers Update Dray and auto rebuilds.
  upkeep: boolean;
  /// The server updates a base's agents.
  agentUpkeep: boolean;
  /// Its agents were just checked, and none is behind.
  current: boolean;
  onEdit: () => void;
  onWatch: () => void;
  onRebuild: () => void;
  onUpdate: () => void;
  onUpdateAgents: () => void;
  /// The reader's local schedule, none for off.
  onAuto: (local: AutoRebuild | null) => void;
}) {
  const ready = !!base && (!!base.snapshot || !!base.kept);
  const building = base?.status === "building";
  // Kept through a job on a built base: a save drops the old snapshot
  // before the new one lands, so `ready` blinks off mid-save.
  const built = ready || (building && !!base?.builtAt);
  const auto = base?.auto ? autoToLocal(base.auto) : null;
  const failedApps = base?.failedApps?.length ?? 0;
  // A cancel puts the base back as it was, so the row says it happened.
  const cancelled = !building && base?.status !== "failed" && !!base?.cancelledAt;
  const detail = building ? (
    base?.job === "updateDray" || base?.job === "signIns" || base?.job === "updateAgents" ? "Updating" : "Building"
  ) : current ? (
    "Up to date"
  ) : base?.status === "failed" ? (
    <button type="button" className="cursor-pointer text-destructive" onClick={onWatch}>
      Failed
    </button>
  ) : ready && base?.builtAt ? (
    <span className="flex items-center gap-1">
      Ready · {shortDate(base.builtAt)}
      {cancelled && (
        <>
          <span>·</span>
          <span>Build cancelled</span>
        </>
      )}
      {failedApps > 0 && (
        <>
          <span>·</span>
          <span className="text-destructive">{failedApps === 1 ? "1 app failed" : `${failedApps} apps failed`}</span>
        </>
      )}
      {auto && (
        <>
          <span>·</span>
          <Repeat className="size-3" aria-label="Auto rebuild" />
          {autoLabel(auto)}
        </>
      )}
    </span>
  ) : cancelled ? (
    "Build cancelled"
  ) : null;
  return (
    <CardRow icon={<IconTile><FolderIcon /></IconTile>} title={name} detail={detail}>
      {building ? (
        <Button variant="outline" size="sm" onClick={onWatch}>
          <Spinner />
        </Button>
      ) : ready ? (
        <>
          {update && <UpdateChip label={update} onClick={onUpdate} />}
          <Button variant="outline" size="sm" onClick={onRebuild}>
            Rebuild
          </Button>
        </>
      ) : (
        <Button variant={primary ? "default" : "outline"} size="sm" disabled={locked} onClick={onEdit}>
          Set up
        </Button>
      )}
      {built && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label={`${name} base`}>
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-46">
            <DropdownMenuItem className="text-ui" onSelect={onEdit}>
              Edit
            </DropdownMenuItem>
            {agentUpkeep && (
              <DropdownMenuItem className="text-ui" disabled={building} onSelect={onUpdateAgents}>
                {UPDATE_AGENTS}
              </DropdownMenuItem>
            )}
            {upkeep && (
              <>
                <DropdownMenuSeparator />
                <AutoRebuildMenu auto={auto} onChange={onAuto} />
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </CardRow>
  );
}

/// A new schedule starts at 03:00 on a Monday, the quiet end of the week.
const AUTO_START: AutoRebuild = { every: "daily", day: 0, minute: 3 * 60 };

const HOURS = Array.from({ length: 24 }, (_, h) => h * 60);

/// Auto rebuild in a base's ⋯ menu: Off, Daily or Weekly, then the day and
/// time, all in the reader's own zone. Paper: "Cloud for bots, Sandboxes", S23.
function AutoRebuildMenu({ auto, onChange }: { auto: AutoRebuild | null; onChange: (next: AutoRebuild | null) => void }) {
  const every = auto?.every ?? "off";
  // The pick sits beside the chevron, as Paper draws it, not pushed apart from it.
  const value = (v: string) => (
    <span className="ml-auto flex items-center gap-1.5 pl-3 text-muted-foreground">
      {v}
      <ChevronRight />
    </span>
  );
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger className="text-ui" trailingIcon={value(every === "off" ? "Off" : every === "daily" ? "Daily" : "Weekly")}>
        Auto rebuild
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="w-42">
        <DropdownMenuRadioGroup
          value={every}
          onValueChange={(next) => onChange(next === "off" ? null : { ...(auto ?? AUTO_START), every: next as Every })}
        >
          <DropdownMenuRadioItem className="text-ui" value="off" onSelect={(e) => e.preventDefault()}>
            Off
          </DropdownMenuRadioItem>
          <DropdownMenuRadioItem className="text-ui" value="daily" onSelect={(e) => e.preventDefault()}>
            Daily
          </DropdownMenuRadioItem>
          <DropdownMenuRadioItem className="text-ui" value="weekly" onSelect={(e) => e.preventDefault()}>
            Weekly
          </DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>
        {auto && (
          <>
            <DropdownMenuSeparator />
            {auto.every === "weekly" && (
              <DropdownMenuSub>
                <DropdownMenuSubTrigger className="text-ui" trailingIcon={value(DAYS[auto.day])}>
                  Day
                </DropdownMenuSubTrigger>
                <DropdownMenuSubContent>
                  <DropdownMenuRadioGroup value={String(auto.day)} onValueChange={(d) => onChange({ ...auto, day: Number(d) })}>
                    {DAYS.map((day, i) => (
                      <DropdownMenuRadioItem key={day} className="text-ui" value={String(i)}>
                        {day}
                      </DropdownMenuRadioItem>
                    ))}
                  </DropdownMenuRadioGroup>
                </DropdownMenuSubContent>
              </DropdownMenuSub>
            )}
            <DropdownMenuSub>
              <DropdownMenuSubTrigger className="text-ui" trailingIcon={value(clockTime(auto.minute))}>
                At
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="max-h-80 overflow-y-auto">
                <DropdownMenuRadioGroup value={String(auto.minute)} onValueChange={(m) => onChange({ ...auto, minute: Number(m) })}>
                  {HOURS.map((minute) => (
                    <DropdownMenuRadioItem key={minute} className="text-ui" value={String(minute)}>
                      {clockTime(minute)}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          </>
        )}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}

const UPDATE_AGENTS = "Update agents";

/// Update Dray, as Settings › Servers' row offers a newer release.
function UpdateChip({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      aria-label={label.startsWith("Update") ? label : `Update Dray to ${label}`}
      className="bg-accent-mention/15 pl-2 text-accent-mention hover:bg-accent-mention/25 hover:text-accent-mention dark:hover:bg-accent-mention/25"
    >
      <ArrowUpFromLine />
      {label}
    </Button>
  );
}

/// The release a server needs for account `id`: Boat's first, the other
/// providers' since each call took a provider, a second account on one
/// since calls took an account.
const since = (id: SandboxId) => (id === "boat" ? SINCE.boat : id.includes("-") ? SINCE.sandboxAccounts : SINCE.sandboxes);

/// Where each provider makes an API key: a plugin's says in its manifest,
/// or nowhere.
const KEYS: Record<string, string> = {
  boat: "https://boat.dev/dashboard?tab=api-keys",
  instabox: "https://dashboard.instabox.sh/api-keys",
  agent37: "https://www.agent37.com/dashboard",
  e2b: "https://e2b.dev/dashboard?tab=keys",
};

const keyPage = (p: SandboxProvider): string | null => KEYS[p] ?? pluginOf(p)?.keyUrl ?? null;

/// Connecting a provider: open it to make a key, or paste one, kept on the server
/// picked — This Mac, or one a bot lives on.
function ConnectDialog({
  open,
  server,
  onClose,
  onConnected,
  add = false,
}: {
  open: boolean;
  server: ServerId;
  onClose: () => void;
  /// With the id of the account the key went to.
  onConnected: (server: ServerId, id: SandboxId) => void;
  /// A new account on the provider, whose id the server picks.
  add?: boolean;
}) {
  const { id: account, provider, api, label } = useSandbox();
  // A plugin is a server's own, so its key goes on a server holding it.
  const holding = pluginOf(provider)?.servers;
  const servers = useServers().filter((s) => !s.cloud && !s.via && s.status === "connected" && (!holding || holding.includes(s.id)));
  const page = keyPage(provider);
  const first = page ? "choose" : "key";
  const [step, setStep] = useState<"choose" | "key">(first);
  const [key, setKey] = useState("");
  const [on, setOn] = useState<ServerId>(server);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const old = (id: ServerId) => olderThan(servers.find((s) => s.id === id), add ? SINCE.sandboxAccounts : since(account));
  const tooOld = old(on) || (error instanceof ServerTooOld && error.server === on);
  // Back on a newer release, the refusal no longer holds.
  const onRelease = servers.find((s) => s.id === on)?.release;
  useEffect(() => setError(null), [onRelease]);
  useEffect(() => {
    if (!open) return;
    setStep(first);
    setKey("");
    setOn(holding && !holding.includes(server) ? holding[0] : server);
    setError(null);
  }, [open, server]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!key.trim()) return;
    setBusy(true);
    setError(null);
    (add ? addSandbox(provider, on, key) : api.connect(on, key).then(() => account))
      .then((id) => onConnected(on, id), setError)
      .finally(() => setBusy(false));
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      {step === "choose" ? (
        <DialogContent className="sm:max-w-100">
          <DialogTitle className="sr-only">Connect {label}</DialogTitle>
          <div className="flex flex-col items-center gap-5 px-3 pt-6 pb-3">
            <span className="flex size-14 items-center justify-center rounded-2xl bg-(--veil-raised) [&>svg]:size-7">
              <SandboxIcon provider={provider} />
            </span>
            <p className="text-lg font-medium tracking-[-0.01em]">Connect {label}</p>
            <div className="flex w-60 flex-col gap-2">
              <Button
                onClick={() => {
                  if (page) void openUrl(page).catch(console.error);
                  setStep("key");
                }}
              >
                Open {label}
                <ArrowUpRight />
              </Button>
              <Button variant="ghost" onClick={() => setStep("key")}>
                I have a key
              </Button>
            </div>
          </div>
        </DialogContent>
      ) : (
        <DialogContent className="sm:max-w-110">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2 [&>svg]:size-4">
              <SandboxIcon provider={provider} />
              Connect {label}
            </DialogTitle>
          </DialogHeader>
          <form onSubmit={submit} className="flex flex-col gap-4">
            <label className="flex flex-col gap-2">
              <span className="text-ui font-medium">API key</span>
              <Input
                type="password"
                autoComplete="off"
                autoFocus
                aria-label="API key"
                value={key}
                onChange={(e) => setKey(e.target.value)}
              />
            </label>
            <div className="flex items-center gap-2">
              <span className="flex-1 text-ui font-medium">Keep the key on</span>
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button type="button" variant="outline" size="sm">
                    <ServerMark server={on} />
                    {serverName(on)}
                    <ChevronDown />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="min-w-56">
                  {[LOCAL, ...servers.map((s) => s.id)].filter((id) => !holding || holding.includes(id)).map((id) => (
                    <DropdownMenuItem
                      key={id}
                      className="gap-2 text-ui"
                      onSelect={() => {
                        setOn(id);
                        setError(null);
                      }}
                    >
                      <ServerMark server={id} />
                      <span className="flex-1">{serverName(id)}</span>
                      {old(id) && <span className="text-xs whitespace-nowrap text-muted-foreground">Needs update</span>}
                      {id === on && <Check className="size-3.5" />}
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
            {tooOld ? <ServerUpdateLine server={on} /> : <FailureLine error={error} />}
            <div className="flex justify-end gap-2 pt-1">
              {page && (
                <Button type="button" variant="outline" size="sm" onClick={() => setStep("choose")}>
                  Back
                </Button>
              )}
              <Button type="submit" size="sm" disabled={busy || !key.trim() || tooOld}>
                {busy ? <Spinner /> : "Connect"}
              </Button>
            </div>
          </form>
        </DialogContent>
      )}
    </Dialog>
  );
}

function ServerMark({ server }: { server: ServerId }) {
  const kind = useServers().find((s) => s.id === server)?.kind;
  return server === LOCAL ? <LaptopIcon className="size-3.5" /> : <KindIcon kind={kind} className="size-3.5" />;
}

/// One agent's sign-in on the reader's sandbox: the step it is on while the
/// sandbox is made, woken and the agent installed, then its page, its code
/// where it shows one, and for Claude the code its page gives back. Paper:
/// "Cloud for bots, Sandboxes", S11 to S15. Where the agent takes an API key,
/// the Agents page's choice of method comes first; a key is stored on the
/// sandbox and followed through the same steps.
function SignInDialog({ server, agent, onClose }: { server: ServerId; agent: BoatAgent; onClose: () => void }) {
  const { api, label } = useSandbox();
  const look = lookOf(agent);
  const [attempt, setAttempt] = useState(0);
  const [progress, setProgress] = useState<SignInProgress | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [code, setCode] = useState("");
  const [copied, copy] = useCopied();
  const choices = useSignInChoices(agent);
  const [pick, setPick] = useState<KeyPick>(NO_KEY);
  const keyed = !!pick.method;
  // Whether the key went off: the progress drawn is then the key's.
  const [sent, setSent] = useState(false);
  const [ending, setEnding] = useState(false);

  useEffect(() => {
    let live = true;
    setProgress(null);
    setError(null);
    setCode("");
    // Picking the key ends a login already under way, and Save waits for
    // that: a cancel landing after the key started would end the key's run.
    if (keyed) {
      setEnding(true);
      void api
        .signInCancel(server)
        .catch(() => {})
        .finally(() => live && setEnding(false));
      return () => {
        live = false;
      };
    }
    api.signInStart(server, agent).then(
      (p) => live && setProgress(p),
      (e) => live && setError(e),
    );
    return () => {
      live = false;
    };
  }, [server, agent, attempt, keyed]);

  const saveKey = (e: FormEvent) => {
    e.preventDefault();
    if (!pick.method || !keyReady(choices, pick) || ending) return;
    setError(null);
    setSent(true);
    api.signInKey(server, agent, pick.method.id, pick.provider, pick.key.trim()).then(setProgress, setError);
  };
  // A failed key goes back to its form, the key still in it.
  const retryKey = () => {
    setSent(false);
    setProgress(null);
    setError(null);
  };

  // Each answer arms the next ask; the server asks the sandbox at most every
  // 3 seconds while the reader is at the page.
  const state = progress?.state;
  useEffect(() => {
    if (!progress || state === "done" || state === "failed") return;
    let live = true;
    const timer = setTimeout(
      () =>
        void api.signInProgress(server).then(
          (next) => {
            if (!live) return;
            if (next?.agent === agent) setProgress(next);
            else setError("The sign-in ended. Start it again.");
          },
          () => live && setProgress({ ...progress }),
        ),
      state === "waiting" ? 1500 : 1000,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [progress, state, server, agent]);

  useEffect(() => {
    if (state !== "done") return;
    const timer = setTimeout(onClose, 600);
    return () => clearTimeout(timer);
  }, [state, onClose]);

  // A code on its way is never walked away from: Claude's answer to it is
  // what the reader is waiting on.
  const checking = state === "checking";
  const close = () => {
    if (checking) return;
    if (!error && state !== "done" && state !== "failed") void api.signInCancel(server).catch(() => {});
    onClose();
  };

  const sendCode = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!code.trim() || !progress) return;
    keepCaret(e.currentTarget);
    setProgress({ ...progress, state: "checking", step: "Checking code", error: null });
    // The server moves the progress on to its answer, which the next read
    // brings; a refusal arrives there in Claude's words.
    void api.signInCode(server, code).catch(() => {});
  };

  const atPage = !!progress?.url && (state === "waiting" || checking);
  // A device flow waits on its vendor; a pasted code needs no line saying so.
  const line = !!progress && state !== "failed" && !(state === "waiting" && progress.paste);

  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="sm:max-w-100" showClose={!checking} dismissible={!checking}>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2 [&>svg]:size-4">
            {look.icon}
            {look.label} on {label}
          </DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3">
          {!sent && (
            <form onSubmit={saveKey} className="flex flex-col gap-3">
              <SignInChoice choices={choices} pick={pick} onPick={setPick} />
              {keyed && (
                <Button type="submit" className="self-end" disabled={!keyReady(choices, pick) || ending}>
                  {ending && <Spinner className="size-3.5" />}
                  Save
                </Button>
              )}
            </form>
          )}
          {!keyed && !progress && !error && <StepLine state="running" label="Starting sign-in" />}
          {!keyed && atPage && progress?.url && (
            <>
              <Button disabled={checking} onClick={() => void openUrl(progress.url!).catch(console.error)}>
                Open sign-in page
                <ArrowUpRight />
              </Button>
              {progress.code && (
                <div className="flex items-center gap-2">
                  <Input readOnly aria-label="Code" value={progress.code} className="flex-1 text-center text-base font-medium tracking-widest" />
                  <Button variant="outline" size="icon" aria-label="Copy code" onClick={() => void copy(progress.code!)}>
                    {copied ? <Check /> : <Copy />}
                  </Button>
                </div>
              )}
              {progress.paste && (
                <form onSubmit={sendCode} className="flex items-center gap-2">
                  <Input
                    autoComplete="off"
                    placeholder="Code"
                    aria-label="Code"
                    type="password"
                    value={code}
                    onChange={(e) => setCode(e.target.value)}
                    busy={checking}
                    className="flex-1"
                  />
                  <Button type="submit" disabled={checking || !code.trim()}>
                    Done
                  </Button>
                </form>
              )}
            </>
          )}
          {line && progress && (
            <StepLine
              state={state === "done" ? "done" : "running"}
              label={progress.step}
              dim={state === "waiting" || checking}
            />
          )}
          {state === "failed" && progress && (
            <>
              <StepLine state="failed" label={progress.step} />
              {progress.error && <p className="text-ui break-words text-destructive">{progress.error}</p>}
            </>
          )}
          {error !== null && <FailureLine error={error} />}
          {(state === "failed" || (error !== null && !(error instanceof ServerTooOld))) && (
            <div className="flex justify-end">
              <Button
                variant={progress?.expired ? "default" : "outline"}
                size="sm"
                onClick={() => (keyed ? retryKey() : setAttempt((n) => n + 1))}
              >
                {progress?.expired ? "Start again" : "Try again"}
              </Button>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

/// The terminal row an added agent signs in on, on the sign-ins sandbox.
const ACP_SIGN_IN_ROW = "sandbox-sign-ins";

type AcpStep = "waking" | "adding" | "starting" | "terminal" | "saving";

const ACP_STEPS: { step: AcpStep; label: string }[] = [
  { step: "waking", label: "Waking the sign-ins sandbox" },
  { step: "adding", label: "Adding the agent there" },
  { step: "starting", label: "Starting its sign-in" },
];

/// An added agent's sign-in on the sign-ins sandbox, in its own terminal
/// there. Done has the server note what the sign-in wrote in the home folder
/// and the keyring, which every base then takes with the built-in logins.
function AcpSignInDialog({ server, agent, onClose }: { server: ServerId; agent: AcpAgent; onClose: () => void }) {
  const { api, label } = useSandbox();
  const [attempt, setAttempt] = useState(0);
  const [step, setStep] = useState<AcpStep>("waking");
  const [tab, setTab] = useState<TermTab | null>(null);
  const [error, setError] = useState<unknown>(null);
  const machine = useRef<ServerId | null>(null);

  useEffect(() => {
    let live = true;
    setStep("waking");
    setTab(null);
    setError(null);
    void (async () => {
      const id = await api.homeConnect(server);
      const here = await machineHere(server, id);
      machine.current = here;
      if (!live) return;
      setStep("adding");
      await carryAgent(`acp:${agent.id}`, server, here);
      // Noted after the install, so only what the sign-in writes is carried.
      await api.homeAcpBegin(server, agent.id);
      if (!live) return;
      setStep("starting");
      const next = newTerminal(ACP_SIGN_IN_ROW, here, true);
      const answer = await invoke<AcpSignIn>("acp_agent_sign_in", { id: agent.id, row: ACP_SIGN_IN_ROW, home: true, n: next.n }, here);
      if (!live) return;
      if (answer.command) setTab(next);
      setStep("terminal");
    })().catch((e) => live && setError(e));
    return () => {
      live = false;
    };
  }, [api, server, agent.id, attempt]);

  const endTerminal = () => {
    // Its screen held what the reader typed, a key among it.
    if (tab) void invoke("terminal_close", { sessionId: ACP_SIGN_IN_ROW, home: true, n: tab.n }, tab.server).catch(() => {});
  };
  const close = () => {
    if (step === "saving") return;
    endTerminal();
    void api.homeDisconnect(server).catch(() => {});
    onClose();
  };
  const done = () => {
    setStep("saving");
    setError(null);
    endTerminal();
    api.homeAcpFinish(server, agent.id).then(onClose, (e) => {
      setError(e);
      setStep("terminal");
    });
  };

  const at = ACP_STEPS.findIndex((s) => s.step === step);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent
        className="sm:max-w-180"
        showClose={step !== "saving"}
        // Escape is the agent's while its terminal is up (omp's setup moves on
        // with it), and a stray click would end a sign-in half typed.
        dismissible={step !== "saving" && !tab}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2 [&>svg]:size-4">
            <AgentIcon harness={`acp:${agent.id}`} className="size-4" />
            {agent.label} on {label}
          </DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3">
          {at >= 0 &&
            ACP_STEPS.slice(0, at + 1).map((s, i) => (
              <StepLine key={s.step} state={i < at ? "done" : error !== null ? "failed" : "running"} label={s.label} />
            ))}
          {(step === "terminal" || step === "saving") && (
            <>
              {tab ? (
                <>
                  <p className="text-ui text-muted-foreground">
                    Sign in below, then press Done. Every new task on {label} starts with this sign-in.
                  </p>
                  <div className="flex h-90 flex-col overflow-hidden rounded-lg border border-border/60">
                    <TerminalPane server={tab.server} row={ACP_SIGN_IN_ROW} home n={tab.n} active={step === "terminal"} outside />
                  </div>
                </>
              ) : (
                <StepLine state="done" label="Signed in" />
              )}
              <div className="flex justify-end">
                <Button size="sm" disabled={step === "saving"} onClick={done}>
                  {step === "saving" && <Spinner className="size-3.5" />}
                  Done
                </Button>
              </div>
            </>
          )}
          {error !== null && <FailureLine error={error} />}
          {error !== null && step !== "terminal" && (
            <div className="flex justify-end">
              <Button variant="outline" size="sm" onClick={() => setAttempt((n) => n + 1)}>
                Try again
              </Button>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

/// A sign-in's step, as a short label with its state's mark.
function StepLine({ state, label, dim = false }: { state: BuildStep["state"]; label: string; dim?: boolean }) {
  return (
    <p className={cn("flex h-8 items-center gap-2 text-ui font-medium", dim && "text-muted-foreground")}>
      <StepMark state={state} />
      {label}
    </p>
  );
}

/// Picks a repo the reader's GitHub account reaches, as signed in there,
/// to set up a base for: any repo, not only one Dray has a checkout of.
/// Paper: "Cloud for bots, Sandboxes", S17.
function RepoDialog({
  server,
  bases,
  onClose,
  onPick,
}: {
  server: ServerId;
  bases: BoatBase[];
  onClose: () => void;
  onPick: (repo: string) => void;
}) {
  const { api } = useSandbox();
  const [repos, setRepos] = useState<GithubRepo[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.githubRepos(server).then(
      (list) => live && setRepos(list),
      (e) => live && setError(e),
    );
    return () => {
      live = false;
    };
  }, [server]);

  const wanted = query.trim().toLowerCase();
  const shown = (repos ?? []).filter((r) => !wanted || r.slug.toLowerCase().includes(wanted));
  const hasBase = (slug: string) => bases.some((b) => sameRepo(b.repo, slug) && (b.snapshot || b.kept));

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-110">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2 [&>svg]:size-4">
            <GitHubIcon />
            Base from GitHub
          </DialogTitle>
        </DialogHeader>
        <div className="flex flex-col gap-3">
          <div className="relative">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              autoFocus
              aria-label="Search repos"
              placeholder="Search repos"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="pl-8"
            />
          </div>
          {repos === null && !error && <StepLine state="running" label="Reading GitHub repos" dim />}
          <FailureLine error={error} />
          {repos !== null && (
            <div className="-mx-1 flex max-h-80 flex-col overflow-y-auto px-1">
              {shown.length === 0 ? (
                <p className="flex h-12 items-center px-2 text-ui text-muted-foreground">No repos</p>
              ) : (
                shown.map((repo) => {
                  const [owner, name] = repo.slug.split("/");
                  return (
                    <button
                      key={repo.slug}
                      type="button"
                      onClick={() => setPicked(repo.slug)}
                      onDoubleClick={() => onPick(repo.slug)}
                      className={cn(
                        "flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-lg px-2 text-left outline-none hover:bg-(--veil-raised) focus-visible:ring-3 focus-visible:ring-ring/50",
                        picked === repo.slug && "bg-(--veil-raised)",
                      )}
                    >
                      <IconTile>
                        <FolderIcon />
                      </IconTile>
                      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <span className="truncate text-ui font-medium">{name}</span>
                        <span className="truncate text-xs text-muted-foreground">{owner}</span>
                      </span>
                      {hasBase(repo.slug) && <CheckIcon className="size-4 shrink-0 text-accent-add" />}
                      {picked === repo.slug && <Check className="size-3.5 shrink-0" />}
                    </button>
                  );
                })
              )}
            </div>
          )}
          <div className="flex justify-end">
            <Button size="sm" disabled={!picked} onClick={() => picked && onPick(picked)}>
              Set up
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function StepMark({ state }: { state: BuildStep["state"] }) {
  if (state === "done") return <CheckIcon className="size-4 shrink-0 text-accent-add" />;
  if (state === "running") return <Spinner className="size-4 shrink-0" />;
  if (state === "failed") return <span className="size-4 shrink-0 rounded-full bg-destructive" />;
  return (
    <svg viewBox="0 0 24 24" aria-hidden className="size-4 shrink-0 text-muted-foreground/40">
      <circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" strokeWidth="2" />
    </svg>
  );
}

/// The error a failed step carries in its detail. A server before steps
/// carried theirs left the install command or the app's path there, which is
/// no error, so it counts only where the build's or an app's error matches.
function stepError(base: BoatBase, step: BuildStep): string | null {
  if (step.state !== "failed" || !step.detail) return null;
  const said = step.log || step.detail === base.error || base.failedApps?.some((f) => f.error === step.detail);
  return said ? step.detail : null;
}

/// A failed step's whole output, as the server kept it, scrolled to its end,
/// where build tools say why they stopped.
function LogDialog({ server, repo, step, title, onClose }: { server: ServerId; repo: string; step: string; title: string; onClose: () => void }) {
  const { api } = useSandbox();
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [copied, copy] = useCopied();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let live = true;
    api.log(server, repo, step).then(
      (log) => live && setText(log),
      (e) => live && setError(e),
    );
    return () => {
      live = false;
    };
  }, [api, server, repo, step]);
  useEffect(() => {
    if (text !== null && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [text]);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent showClose className="sm:max-w-180">
        <DialogHeader>
          <DialogTitle className="pr-8">{title}</DialogTitle>
        </DialogHeader>
        {text === null && !error && <StepLine state="running" label="Reading log" dim />}
        <FailureLine error={error} />
        {text !== null && (
          <div
            ref={box}
            className="max-h-[60vh] min-h-24 overflow-auto rounded-lg bg-(--veil-raised) px-3 py-2 text-xs break-words whitespace-pre-wrap select-text"
          >
            {text || "Empty"}
          </div>
        )}
        <div className="flex justify-end gap-2">
          {text && (
            <Button variant="outline" size="sm" onClick={() => void copy(text)}>
              {copied ? <Check /> : <Copy />}
              {copied ? "Copied" : "Copy"}
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={onClose}>
            Close
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/// A base building, step by step, over the Sandboxes page.
function BuildDialog({
  server,
  base,
  name,
  onCancel,
  onClose,
}: {
  server: ServerId;
  base: BoatBase;
  name: string;
  onCancel: () => void;
  onClose: () => void;
}) {
  const { provider, label } = useSandbox();
  const failed = base.status === "failed";
  const [reading, setReading] = useState<BuildStep | null>(null);
  const stepErrors = base.steps.map((step) => stepError(base, step));
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-120" showClose={failed}>
        <DialogHeader>
          <DialogTitle className={cn("flex items-center gap-2 [&>svg]:size-4", failed && "pr-8")}>
            <FolderIcon />
            <span className="flex-1">{name} base</span>
            <span className="flex h-5 items-center gap-1 rounded-md bg-(--veil-raised) px-1.5 text-xs font-medium text-muted-foreground [&>svg]:size-3">
              <SandboxIcon provider={provider} />
              {label}
            </span>
          </DialogTitle>
        </DialogHeader>
        <SettingsCard className="min-w-0 bg-(--veil-raised)">
          {base.steps.map((step, i) => (
            <div key={i}>
              <div className="flex h-10 items-center gap-3 px-3">
                <StepMark state={step.state} />
                <span className={cn("flex-1 text-ui font-medium whitespace-nowrap", step.state === "waiting" && "text-muted-foreground")}>
                  {step.name}
                </span>
                {/* Install's detail is the whole command, a line of cargo fetches long on a repo with many crates. */}
                {step.detail && !stepErrors[i] && (
                  <span className="flex min-w-0 items-center gap-1 text-xs text-muted-foreground [&>svg]:size-3 [&>svg]:shrink-0">
                    {step.detail === `From ${label}` && <SandboxIcon provider={provider} />}
                    <span className="truncate">{step.detail}</span>
                  </span>
                )}
                {step.log && (
                  <Button variant="outline" size="sm" onClick={() => setReading(step)}>
                    Log
                  </Button>
                )}
              </div>
              {stepErrors[i] && (
                <p className="-mt-1 max-h-40 overflow-auto pr-3 pb-2.5 pl-10 text-xs break-words whitespace-pre-wrap text-destructive select-text">
                  {stepErrors[i]}
                </p>
              )}
            </div>
          ))}
        </SettingsCard>
        {failed && base.error && !stepErrors.includes(base.error) && <p className="text-ui break-words text-destructive">{base.error}</p>}
        <div className="flex justify-end gap-2">
          {failed ? (
            <Button variant="outline" size="sm" onClick={onClose}>
              Close
            </Button>
          ) : (
            <>
              <Button variant="outline" size="sm" onClick={onCancel}>
                Cancel
              </Button>
              <Button size="sm" className="pl-2" onClick={onClose}>
                <Minimize2 />
                Run in background
              </Button>
            </>
          )}
        </div>
      </DialogContent>
      {reading?.log && (
        <LogDialog server={server} repo={base.repo} step={reading.log} title={`${reading.name} log`} onClose={() => setReading(null)} />
      )}
    </Dialog>
  );
}

/// Runs `onChange` whenever `server` writes its bases file.
function useBasesChanged(server: ServerId, onChange: () => void) {
  const latest = useRef(onChange);
  latest.current = onChange;
  useEffect(() => {
    const unlisten = listen("boat_bases_changed", ({ server: from }) => {
      if (from === server) latest.current();
    });
    return () => void unlisten.then((stop) => stop());
  }, [server]);
}

/// A project's base setup, as Cloud's project page has it: env vars, how the
/// base starts, runtime and install, and each app's build and test.
function BasePage({
  server,
  repo,
  checkout,
  onFix,
  onBack,
  onBuilding,
}: {
  server: ServerId;
  repo: string;
  checkout: Project | null;
  onFix?: (fix: BaseFix) => Promise<void>;
  onBack: () => void;
  onBuilding: () => void;
}) {
  const { api, label } = useSandbox();
  useOwnSettingsTitle(true);
  const machineName = useServers().find((s) => s.id === server)?.name ?? null;
  const [fixing, setFixing] = useState<string | null>(null);
  const [reading, setReading] = useState<{ step: string; title: string } | null>(null);
  // Takes a read of the bases. Set by the effect below, whose first fills the
  // page: one landing without that lit Save over a blank setup.
  const land = useRef<(all: BoatBase[]) => void>(() => {});
  useBasesChanged(server, () => void api.bases(server).then((all) => land.current(all), () => {}));
  const [base, setBase] = useState<BoatBase | null | undefined>(undefined);
  const [setup, setSetup] = useState<ProjectSave>(() => withDetected(null, null).setup);
  const [detected, setDetected] = useState<Set<string>>(new Set());
  const [revealed, setRevealed] = useState<Record<string, string> | null>(null);
  const [shown, setShown] = useState<Set<string>>(new Set());
  const [openApps, setOpenApps] = useState<Set<string>>(new Set());
  const [from, setFrom] = useState<"new" | "current">("new");
  const [pasting, setPasting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const touched = useRef(false);
  const now = useRef({ setup, openApps });
  now.current = { setup, openApps };
  const everFilled = useRef(false);

  useEffect(() => {
    let live = true;
    let filled = false;
    land.current = (all) => {
      if (!live) return;
      const found = all.find((b) => sameRepo(b.repo, repo)) ?? null;
      setBase(found);
      // The base alone from here on, never the setup being edited: a build's
      // failed apps and status move under the page.
      if (filled) return;
      filled = true;
      const first = !everFilled.current;
      everFilled.current = true;
      // A first read that failed left its error up.
      if (first) setError(null);
      if (found && (found.snapshot || found.kept)) setFrom("current");
      const saved = found?.setup
        ? {
            slug: repo,
            branch: found.setup.branch,
            status: "not_set_up" as const,
            runtime: found.setup.runtime,
            install: found.setup.install,
            workspace: found.setup.workspace,
            apps: found.setup.apps,
            env: found.setup.env,
            build: null,
          }
        : null;
      if (first && touched.current) {
        const { setup: typed, openApps: open } = now.current;
        const next = typedOverSaved(withDetected(saved, null).setup, typed);
        // Its apps come last, one perhaps under a new path.
        const added = next.apps.slice(next.apps.length - typed.apps.length);
        setSetup(next);
        setOpenApps(new Set(added.filter((_, i) => open.has(typed.apps[i].path)).map((a) => a.path)));
      }
      const apply = (detect: Parameters<typeof withDetected>[1]) => {
        if (!live || touched.current) return;
        const next = withDetected(saved, detect);
        setSetup({ ...next.setup, branch: saved?.branch || next.setup.branch });
        setDetected(next.detected);
        setOpenApps(new Set(next.setup.apps.filter((a) => a.enabled).slice(0, 1).map((a) => a.path)));
      };
      apply(null);
      detectSetup(repo, checkout).then(apply, () => {});
    };
    api.bases(server).then(
      (all) => land.current(all),
      (e) => live && setError(e),
    );
    return () => {
      live = false;
    };
  }, [server, repo, checkout]);

  const edit = (change: (s: ProjectSave) => ProjectSave, undetect?: string) => {
    touched.current = true;
    setSetup(change);
    if (undetect) {
      setDetected((d) => {
        const next = new Set(d);
        next.delete(undetect);
        return next;
      });
    }
  };
  const setEnv = (index: number, change: Partial<EnvEdit>) =>
    edit((s) => ({ ...s, env: s.env.map((e, i) => (i === index ? { ...e, ...change } : e)) }));
  const addEnv = (vars: EnvEdit[]) =>
    edit((s) => {
      const env = [...s.env];
      for (const v of vars) {
        const at = env.findIndex((e) => e.name === v.name);
        if (at >= 0) env[at] = v;
        else env.push(v);
      }
      return { ...s, env };
    });
  const reveal = async (name: string) => {
    let values = revealed;
    if (!values) {
      values = await api.reveal(server, repo).catch(() => ({}));
      setRevealed(values);
    }
    setShown((s) => {
      const next = new Set(s);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const save = () =>
    api.saveSetup(server, repo, {
      branch: setup.branch.trim(),
      runtime: setup.runtime,
      install: setup.install,
      workspace: setup.workspace,
      apps: setup.apps,
      env: setup.env.filter((e) => e.name.trim()).map((e) => ({ name: e.name.trim(), value: e.value })),
    });
  const run = (work: () => Promise<unknown>, after: () => void) => {
    setBusy(true);
    setError(null);
    work()
      .then(after, setError)
      .finally(() => setBusy(false));
  };

  const hasBase = !!base && (!!base.snapshot || !!base.kept);
  // The task runs on This Mac and reaches the base's server by name.
  const fix = (app: CloudApp, error: string, log: boolean) => {
    if (!onFix) return;
    setFixing(app.path);
    setError(null);
    onFix({ repo, app: { name: app.name, path: app.path, build: app.build }, error, log, machine: server === LOCAL ? null : machineName })
      .catch(setError)
      .finally(() => setFixing(null));
  };

  return (
    <>
      <div className="flex flex-col gap-2">
        <button
          type="button"
          onClick={onBack}
          className="flex h-5 cursor-pointer items-center gap-1 self-start text-ui text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <ChevronLeft className="size-3" strokeWidth={2.4} />
          Sandboxes
        </button>
        <div className="flex items-center gap-2">
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <h1 className="truncate text-lg font-semibold">{checkout?.name ?? repoName(repo)}</h1>
            <span className="truncate text-ui text-muted-foreground">
              {[repo, setup.branch.trim(), label].filter(Boolean).join(" · ")}
            </span>
          </div>
          <Button variant="outline" disabled={busy || base === undefined} onClick={() => run(save, onBack)}>
            Save
          </Button>
          <Button
            disabled={busy || base === undefined}
            onClick={() => run(() => save().then(() => api.build(server, repo, from === "current")), onBuilding)}
          >
            Build base
          </Button>
        </div>
      </div>
      <FailureLine error={error} className="px-1" />

      <section className="flex flex-col">
        <Heading title="Environment" count={setup.env.length}>
          <Button variant="ghost" size="sm" onClick={() => setPasting(true)}>
            <ClipboardList />
            Paste .env
          </Button>
          <Button variant="ghost" size="sm" onClick={() => addEnv([{ name: "", value: "" }])}>
            <Plus />
            Add
          </Button>
        </Heading>
        <SettingsCard>
          {setup.env.length === 0 ? (
            <CardRow title="None" dim />
          ) : (
            setup.env.map((v, i) => {
              const saved = v.value === null;
              const visible = saved && shown.has(v.name);
              const value = saved ? (visible ? (revealed?.[v.name] ?? "") : "") : (v.value ?? "");
              return (
                <div key={i} className="flex h-12 shrink-0 items-center gap-2 pr-2 pl-3">
                  {saved ? (
                    <span className="w-46 shrink-0 truncate text-ui">{v.name}</span>
                  ) : (
                    <Input
                      aria-label="Name"
                      value={v.name}
                      autoFocus={!v.name}
                      onChange={(e) => setEnv(i, { name: e.target.value.replace(/[^A-Za-z0-9_]/g, "") })}
                      spellCheck={false}
                      className="w-46 shrink-0 bg-card"
                    />
                  )}
                  <div className="relative min-w-0 flex-1">
                    <Input
                      aria-label={v.name || "Value"}
                      type={visible || !saved ? "text" : "password"}
                      value={value}
                      placeholder={saved && !visible ? MASK : undefined}
                      onChange={(e) => setEnv(i, { value: e.target.value })}
                      spellCheck={false}
                      className={cn("bg-card", saved && "pr-8")}
                    />
                    {saved && (
                      <button
                        type="button"
                        aria-label={visible ? "Hide" : "Show"}
                        onClick={() => void reveal(v.name)}
                        className="absolute inset-y-0 right-2 flex cursor-pointer items-center text-muted-foreground hover:text-foreground"
                      >
                        {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                      </button>
                    )}
                  </div>
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Remove ${v.name}`}
                    onClick={() => edit((s) => ({ ...s, env: s.env.filter((_, j) => j !== i) }))}
                    className="text-muted-foreground/70"
                  >
                    <Trash2 />
                  </Button>
                </div>
              );
            })
          )}
        </SettingsCard>
      </section>

      <section className="flex flex-col">
        <Heading title="Setup" />
        <SettingsCard>
          <div className="flex h-12 shrink-0 items-center gap-2 px-3">
            <span className="w-14 shrink-0 text-ui text-muted-foreground">Base</span>
            <DropdownMenu>
              <DropdownMenuTrigger asChild disabled={!hasBase}>
                <button
                  type="button"
                  className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-lg bg-card px-2.5 text-left text-ui ring-1 ring-border outline-none focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-default"
                >
                  <span className="flex-1">{from === "current" ? "Current" : "New"}</span>
                  <ChevronDown className="size-3 text-muted-foreground" strokeWidth={2.4} />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start" className="min-w-60">
                {(["new", "current"] as const).map((pick) => (
                  <DropdownMenuItem key={pick} className="text-ui" onSelect={() => setFrom(pick)}>
                    <span className="flex-1">{pick === "current" ? "Current" : "New"}</span>
                    {from === pick && <Check className="size-3.5" />}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
          <Field
            label="Runtime"
            value={setup.runtime}
            detected={detected.has("runtime")}
            onChange={(runtime) => edit((s) => ({ ...s, runtime }), "runtime")}
          />
          <Field
            label="Install"
            value={setup.install}
            detected={detected.has("install")}
            onChange={(install) => edit((s) => ({ ...s, install }), "install")}
          />
        </SettingsCard>
      </section>

      <section className="flex flex-col">
        <Heading title="Apps" count={[setup.apps.length, setup.workspace].filter((x) => x !== null && x !== "").join(" · ")}>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              const path = `app-${setup.apps.length + 1}`;
              edit((s) => ({ ...s, apps: [...s.apps, { name: "", path, enabled: true, build: "", test: "" }] }));
              setOpenApps((o) => new Set(o).add(path));
            }}
          >
            <Plus />
            Add
          </Button>
        </Heading>
        <SettingsCard>
          {setup.apps.length === 0 ? (
            <CardRow title="None" dim />
          ) : (
            setup.apps.map((app) => (
              <AppRow
                key={app.path}
                app={app}
                open={openApps.has(app.path)}
                detected={detected}
                failed={base?.failedApps?.find((f) => f.path === app.path)?.error ?? null}
                onLog={(() => {
                  const log = base?.failedApps?.find((f) => f.path === app.path)?.log;
                  return log ? () => setReading({ step: log, title: `Build ${app.name} log` }) : undefined;
                })()}
                fixing={fixing === app.path}
                onFix={
                  onFix &&
                  (() => {
                    const failed = base?.failedApps?.find((f) => f.path === app.path);
                    if (failed) fix(app, failed.error, !!failed.log);
                  })
                }
                onToggleOpen={() =>
                  setOpenApps((o) => {
                    const next = new Set(o);
                    if (next.has(app.path)) next.delete(app.path);
                    else next.add(app.path);
                    return next;
                  })
                }
                onChange={(change, key) =>
                  edit((s) => ({ ...s, apps: s.apps.map((a) => (a.path === app.path ? { ...a, ...change } : a)) }), key)
                }
              />
            ))
          )}
        </SettingsCard>
      </section>

      {reading && <LogDialog server={server} repo={repo} step={reading.step} title={reading.title} onClose={() => setReading(null)} />}
      <PasteEnv
        open={pasting}
        onClose={() => setPasting(false)}
        onAdd={(vars) => {
          addEnv(vars);
          setPasting(false);
        }}
      />
    </>
  );
}
