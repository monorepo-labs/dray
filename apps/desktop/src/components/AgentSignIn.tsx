import { ArrowUpRight, Check, Copy } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";

import { FailureLine } from "@/components/ServerUpdateLine";
import { keyReady, NO_KEY, SignInChoice, useSignInChoices, type KeyPick } from "@/components/settings/SignInMethod";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { asleepById, resumeToLook } from "@/lib/boat";
import { NoBrowser } from "@/lib/analytics";
import { agentLogin, harnessOfSignIn, signInLabel, type SignInAgent, type SignInStart } from "@/lib/cloudBots";
import { keepCaret } from "@/lib/secretKeys";
import { serverName } from "@/lib/servers";
import { ServerTooOld } from "@/lib/serverUpdate";
import { invoke, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { AgentAvailability } from "@/types/events";

/// Fresh codes one opening of the sign-in asks for on its own.
const FRESH_CODES = 5;

/// Signs an agent in on `server` through the agent's own login, run there:
/// Claude's and Antigravity's link and pasted code, or a device code for the
/// rest. Where the agent takes an API key, the Agents page's choice of method
/// comes first, and a key is saved through that page's own route. A machine asleep is woken first, and an agent it lacks is installed
/// there by its vendor's own installer. The login lands in the agent's own store on that machine;
/// Dray never sees it.
export default function AgentSignIn({
  server,
  agent,
  onClose,
  onFail,
  layer,
}: {
  server: ServerId;
  /// The agent to sign in; null closes the dialog.
  agent: SignInAgent | null;
  /// `failure` is the error on screen when the reader closed it, if any.
  onClose: (signedIn: boolean, failure?: unknown) => void;
  /// A device sign-in failed, told as it happens: a reader may quit over the
  /// error rather than close it.
  onFail?: (error: unknown) => void;
  /// A z-index class for overlay and dialog both, raised over onboarding.
  layer?: string;
}) {
  const [start, setStart] = useState<SignInStart | null>(null);
  /// What runs before the login can start: the wake, then any install.
  const [step, setStep] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const done = useRef(false);
  /// The login on screen, null once it is closed: a code refused after that
  /// asks for no fresh link, and says nothing in the sign-in opened next.
  const open = useRef<object | null>(null);
  /// The last cancel sent: a start overtaking it on the server is ended by it.
  const cancelled = useRef<Promise<unknown>>(Promise.resolve());
  // Bumped once a server too old for the sign-in has updated: it starts again
  // on the new release rather than leaving "up to date" over a dead spinner.
  const [attempt, setAttempt] = useState(0);
  const choices = useSignInChoices(agent);
  const [pick, setPick] = useState<KeyPick>(NO_KEY);
  const keyed = !!pick.method;

  // The machine is ready for either method: woken, and the agent on it. A key
  // saved for an agent the machine lacks would leave a bot that can't run it.
  const [ready, setReady] = useState(false);

  useEffect(() => setPick(NO_KEY), [agent, server]);

  useEffect(() => {
    if (!agent) return;
    setReady(false);
    setError(null);
    let live = true;
    void (async () => {
      try {
        // A login needs the machine's own terminal, so a sleeping one is woken
        // the way a send wakes it.
        if (asleepById(server)) {
          setStep("Starting");
          try {
            await resumeToLook(server);
          } catch (e) {
            throw `Couldn't start ${serverName(server)}: ${e}`;
          } finally {
            if (live) setStep(null);
          }
          if (!live) return;
        }
        // Only an agent this machine can't run yet: asking costs a probe, and
        // the install is the vendor's own script, a minute or more.
        const harness = harnessOfSignIn(agent);
        if (harness && harness !== "claude_code" && harness !== "codex") {
          const all = await invoke<AgentAvailability[]>("agent_availability", {}, server).catch(() => []);
          if (!live) return;
          if (all.find((a) => a.harness === harness)?.available === false) {
            setStep(`Installing ${signInLabel(agent)}`);
            await invoke("install_agent", { harness }, server).finally(() => live && setStep(null));
            if (!live) return;
          }
        }
        setReady(true);
      } catch (e) {
        if (live) setError(e);
      }
    })();
    return () => {
      live = false;
    };
  }, [agent, server, attempt]);

  useEffect(() => {
    if (!agent || !ready || keyed) return;
    done.current = false;
    const mine = {};
    open.current = mine;
    setStart(null);
    setCode("");
    setCopied(false);
    setError(null);
    let live = true;
    void (async () => {
      try {
        await cancelled.current;
        if (!live) return;
        let started = await agentLogin.start(server, agent);
        if (!live) return;
        setStart(started);
        if (agent === "claude" || agent === "antigravity") return;
        // A device flow ends on the agent's own page: wait for it to say so.
        // One dropped connection or a lapsed code ends the agent's wait, so a
        // fresh code takes its place rather than an error to start over from.
        for (let fresh = 0; live; ) {
          try {
            if (!(await agentLogin.wait(server))) continue;
            done.current = true;
            if (live) onClose(true);
            return;
          } catch (e) {
            if (!live || fresh++ === FRESH_CODES) throw e;
            setStart(null);
            setCopied(false);
            const next = await agentLogin.again(server, agent);
            if (!live) return;
            setStart(next ?? started);
            if (!next) throw e;
            started = next;
          }
        }
      } catch (e) {
        if (!live) return;
        setError(e);
        onFail?.(e);
      }
    })();
    return () => {
      live = false;
      if (open.current === mine) open.current = null;
      setBusy(false);
      // A sign-in left open keeps the agent waiting on that machine.
      if (!done.current) cancelled.current = agentLogin.cancel(server);
    };
    // `onClose` and `onFail` change every render; the sign-in is per opening.
  }, [agent, server, ready, keyed, attempt]);

  const saveKey = () => {
    const harness = agent && harnessOfSignIn(agent);
    if (!harness || !ready || !pick.method || !keyReady(choices, pick) || busy) return;
    setBusy(true);
    setError(null);
    invoke("add_agent_account", { harness, provider: pick.provider, auth: pick.method.id, key: pick.key.trim() }, server)
      .then(
        () => {
          done.current = true;
          onClose(true);
        },
        setError,
      )
      .finally(() => setBusy(false));
  };

  const submit = () => {
    if (keyed) return saveKey();
    if (!code.trim() || busy) return;
    const mine = open.current;
    const closed = () => open.current !== mine;
    setBusy(true);
    setError(null);
    agentLogin
      .finish(server, code.trim())
      .then(
        () => {
          if (!closed()) done.current = true;
          else if (open.current) return;
          onClose(true);
        },
        (e) => {
          if (closed()) return;
          setError(e);
          // Claude takes one code per link: a fresh link for the next try.
          setStart(null);
          setCode("");
          if (agent) {
            void agentLogin.start(server, agent).then(
              (next) => !closed() && setStart(next),
              (e2) => !closed() && setError(e2 instanceof ServerTooOld ? e2 : `${e} · ${e2}`),
            );
          }
        },
      )
      .finally(() => !closed() && setBusy(false));
  };

  const openPage = () => {
    if (!start) return;
    setError((was: unknown) => (was instanceof NoBrowser ? null : was));
    openUrl(start.url).catch((e) => setError(new NoBrowser(String(e))));
  };

  const label = agent ? signInLabel(agent) : "";
  const device = agent !== "claude" && agent !== "antigravity";

  return (
    <Dialog open={!!agent} onOpenChange={(next) => !next && onClose(false, error ?? undefined)}>
      <DialogContent showClose className={cn("sm:max-w-100", layer)} overlayClassName={layer}>
        <DialogHeader>
          <DialogTitle>Sign in to {label}</DialogTitle>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            keepCaret(e.currentTarget);
            submit();
          }}
        >
          <SignInChoice choices={choices} pick={pick} onPick={setPick} />
          {!keyed && device && start?.code && (
            <div className="flex items-center gap-2 rounded-md bg-foreground/5 px-3 py-2">
              <span className="flex-1 font-mono text-base tracking-[0.12em] select-all">{start.code}</span>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label="Copy"
                onClick={() => {
                  void navigator.clipboard.writeText(start.code ?? "");
                  setCopied(true);
                }}
              >
                {copied ? <Check /> : <Copy />}
              </Button>
            </div>
          )}
          {step && (
            <p className="flex items-center gap-2 text-ui text-muted-foreground">
              <Spinner className="size-3.5" />
              {step}
            </p>
          )}
          {!keyed && (
            <Button type="button" variant={device ? "default" : "outline"} disabled={!start} onClick={openPage}>
              {start ? <ArrowUpRight /> : <Spinner className="size-3.5" />}
              Open {label}
            </Button>
          )}
          {!keyed && !device && (
            <Input
              aria-label="Code"
              placeholder="Code"
              autoComplete="off"
              spellCheck={false}
              value={code}
              data-secret-field
              busy={!start || busy}
              onChange={(e) => setCode(e.target.value)}
            />
          )}
          <FailureLine error={error} onUpdated={() => setAttempt((n) => n + 1)} />
          <div className="flex items-center justify-end gap-2">
            {!keyed && device && start && !error && <Spinner className="mr-auto size-3.5 text-muted-foreground" />}
            <Button type="button" variant="outline" onClick={() => onClose(false, error ?? undefined)}>
              Cancel
            </Button>
            {keyed ? (
              <Button type="submit" disabled={!ready || !keyReady(choices, pick) || busy}>
                {busy && <Spinner className="size-3.5" />}
                Save
              </Button>
            ) : !device && (
              <Button type="submit" disabled={!start || !code.trim() || busy}>
                {busy && <Spinner className="size-3.5" />}
                Sign in
              </Button>
            )}
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
