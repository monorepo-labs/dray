import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";

import { keyReady, NO_KEY, SignInChoice, signInChoices, useSignInChoices, type KeyPick } from "@/components/settings/SignInMethod";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import Spinner from "@/components/ui/spinner";
import { useAgentAccounts } from "@/hooks/useAgentAccounts";
import { rereadAgentAvailability } from "@/hooks/useAgentAvailability";
import { failureOf, trackOnboarding } from "@/lib/analytics";
import { onFocusChange } from "@/lib/focus";
import { agentLabel, HARNESS_ORDER } from "@/lib/model";
import { IS_MAC, IS_WINDOWS } from "@/lib/platform";
import { invoke, LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { AuthOption, Harness, IntegrationsView } from "@/types/events";

export type SetupState = "checking" | "ready" | "signin" | "install" | "installing" | "signing" | "failed";

export type SetupRow = { harness: Harness; label: string; state: SetupState; error: string | null };

/// Off a Mac, gh signs in inside the app ([AgentSignIn]). Agents sign in in a
/// terminal everywhere, where the reader picks a provider and the browser's
/// redirect lands.
const GH_IN_APP = !IS_MAC;

/// fx runs on macOS and Linux alone, so a Windows reader is never offered it.
const HARNESSES = HARNESS_ORDER.filter((h) => !(IS_WINDOWS && h === "fx"));

/// Agents whose shell is Git Bash on Windows: Claude Code runs under it, pi's
/// bash tool needs it.
const ON_GIT_BASH: Harness[] = ["claude_code", "pi"];
const NEEDS_GIT = " needs Git for Windows: ";

export type AgentSetup = {
  rows: SetupRow[];
  ready: SetupRow[];
  /// The one thing to do about `harness`: install it, sign it in, or retry a
  /// failed install in a terminal.
  act: (harness: Harness) => void;
  /// The agent whose way in is being picked: its own login, or an API key.
  choosing: Harness | null;
  closeChoice: () => void;
  /// The agent's own login, in a terminal.
  signInLogin: (harness: Harness) => void;
  /// Saves a key the way the Agents page does; rejects with why not.
  saveKey: (harness: Harness, provider: string | null, auth: string, key: string) => Promise<void>;
};

/// Every agent on this machine, read the way the Accounts tab reads them, plus
/// whatever onboarding is doing about each one right now.
export function useAgentSetup(): AgentSetup {
  const { agents, refresh } = useAgentAccounts("", LOCAL);
  // What this screen started, keyed by agent: the accounts read can't say
  // "installing", and a login in Terminal reads as signed out until it lands.
  const [doing, setDoing] = useState<Partial<Record<Harness, { state: SetupState; error?: string }>>>({});
  const [choosing, setChoosing] = useState<Harness | null>(null);
  // Installs handed to a terminal, looked for again when the window comes back.
  const inTerminal = useRef(new Set<Harness>());
  // Sign-ins started here, reported done once their agent reads signed in.
  const signInsStarted = useRef(new Set<Harness>());
  // Account reads landed so far, and how many had when each sign-in started.
  const reads = useRef(0);
  const signInReads = useRef(new Map<Harness, number>());

  useEffect(
    () =>
      onFocusChange((focused) => {
        if (!focused) return;
        const pending = [...inTerminal.current];
        void Promise.all(pending.map((harness) => invoke<boolean>("recheck_agent", { harness }, LOCAL).catch(() => false))).then(
          (found) => {
            // One still missing stays handed to the terminal, so its card never
            // falls back to the in-app install that already failed.
            pending.forEach((harness, i) => {
              if (!found[i]) return;
              inTerminal.current.delete(harness);
              mark(harness, null);
              trackOnboarding("agent_install", "done", { harness });
            });
            if (found.some(Boolean)) rereadAgentAvailability();
            void refresh();
          },
        );
      }),
    [refresh],
  );

  const mark = (harness: Harness, state: SetupState | null, error?: string) =>
    setDoing((was) => {
      const next = { ...was };
      if (state) next[harness] = { state, error };
      else delete next[harness];
      return next;
    });

  const signIn = useCallback(async (harness: Harness) => {
    signInsStarted.current.add(harness);
    signInReads.current.set(harness, reads.current);
    trackOnboarding("agent_sign_in", "shown", { harness });
    mark(harness, "signing");
    const options = await invoke<AuthOption[]>("agent_auth_options", { harness, provider: null }, LOCAL).catch(() => []);
    // OpenCode 2 lists no way in until a provider is named; "oauth" then runs
    // its own picker.
    const auth = options.find((o) => o.command)?.id ?? "oauth";
    await invoke("run_agent_login", { harness, provider: null, auth, cwd: "" }, LOCAL).catch((err) => {
      mark(harness, "failed", String(err));
      signInsStarted.current.delete(harness);
      trackOnboarding("agent_sign_in", "failed", { harness, ...failureOf(err) });
    });
  }, []);

  /// An agent that also takes an API key asks how first; the rest go
  /// straight to their own login.
  const beginSignIn = async (harness: Harness) => {
    if ((await signInChoices(harness)).options.length > 1) {
      // Back to its plain state, or a choice cancelled after an install
      // leaves the card on Installing with nothing to press.
      mark(harness, null);
      setChoosing(harness);
    } else await signIn(harness);
  };

  const saveKey = async (harness: Harness, provider: string | null, auth: string, key: string) => {
    trackOnboarding("agent_sign_in", "shown", { harness });
    signInsStarted.current.add(harness);
    signInReads.current.set(harness, reads.current);
    try {
      await invoke("add_agent_account", { harness, provider, auth, key }, LOCAL);
    } catch (err) {
      signInsStarted.current.delete(harness);
      trackOnboarding("agent_sign_in", "failed", { harness, ...failureOf(err) });
      throw err;
    }
    await refresh();
  };

  const rows = HARNESSES.map((harness): SetupRow => {
    const agent = agents?.find((a) => a.harness === harness);
    const signedIn = agent?.accounts.some((a) => a.state === "logged_in");
    const known: SetupState = !agent ? "checking" : !agent.installed ? "install" : signedIn ? "ready" : "signin";
    const now = doing[harness];
    // A sign-in that landed wins over "signing"; anything else this screen
    // started wins over the last read.
    const state = known === "ready" || !now ? known : now.state;
    return { harness, label: agent?.label ?? agentLabel(harness), state, error: now?.error ?? null };
  });

  const readyKey = rows
    .filter((r) => r.state === "ready")
    .map((r) => r.harness)
    .join(",");
  useEffect(() => {
    for (const harness of readyKey.split(",") as Harness[]) {
      if (signInsStarted.current.delete(harness)) trackOnboarding("agent_sign_in", "done", { harness });
    }
  }, [readyKey]);

  // A sign-in that can't be read back looks the same as one never finished,
  // so the read's own error is reported, once per agent and run. Only while
  // that sign-in is open, and only a read that landed after it began: one
  // from before it, or after it landed, says nothing about it. Declared after
  // the effect above, so a read that lands the sign-in closes it first.
  useEffect(() => {
    reads.current += 1;
    for (const a of agents ?? []) {
      const since = signInReads.current.get(a.harness);
      const open = signInsStarted.current.has(a.harness) && since !== undefined && reads.current > since;
      if (a.error && open) trackOnboarding("agent_sign_in", "failed", { harness: a.harness, ...failureOf(a.error) });
    }
  }, [agents]);

  const inTerminalInstall = (harness: Harness) => {
    inTerminal.current.add(harness);
    mark(harness, "install");
    void invoke("install_agent_in_terminal", { harness }, LOCAL).catch(() => {});
  };

  /// Git for Windows ahead of an agent on its Git Bash. False where it is
  /// still missing, the card then failed.
  const gitFirst = async (harness: Harness): Promise<boolean> => {
    if (!IS_WINDOWS || !ON_GIT_BASH.includes(harness)) return true;
    mark(harness, "installing");
    try {
      if (await invoke<boolean>("ensure_git", {}, LOCAL)) trackOnboarding("git_install", "done");
      return true;
    } catch (err) {
      trackOnboarding("git_install", "failed", failureOf(err), err);
      mark(harness, "failed", `${agentLabel(harness)}${NEEDS_GIT}${err}`);
      return false;
    }
  };

  const install = async (harness: Harness) => {
    if (!(await gitFirst(harness))) return;
    trackOnboarding("agent_install", "shown", { harness });
    mark(harness, "installing");
    try {
      await invoke("install_agent", { harness }, LOCAL);
    } catch (err) {
      trackOnboarding("agent_install", "failed", { harness, ...failureOf(err) }, err);
      // curl's install could not ask for the password here; sudo can, in a terminal.
      if (String(err) === "no-privilege") return inTerminalInstall(harness);
      return mark(harness, "failed", String(err));
    }
    trackOnboarding("agent_install", "done", { harness });
    rereadAgentAvailability();
    await refresh();
    await beginSignIn(harness);
  };

  const act = (harness: Harness) => {
    const row = rows.find((r) => r.harness === harness);
    if (!row) return;
    const installed = agents?.find((a) => a.harness === harness)?.installed;
    // A failed Git install goes to Git's page and back to the card's own action,
    // which finds a Git installed by hand: run again here, it failed the same
    // way at once and the card never moved. An installed agent's failure was
    // its sign-in's.
    const gitFailed = row.state === "failed" && !!row.error?.includes(NEEDS_GIT);
    if (gitFailed) {
      mark(harness, null);
      void openUrl(GIT_PAGE);
    } else if (row.state === "signin" || row.state === "signing" || (row.state === "failed" && installed))
      void gitFirst(harness).then((ok) => (ok ? beginSignIn(harness) : undefined));
    else if (row.state === "failed" || (row.state === "install" && inTerminal.current.has(harness))) inTerminalInstall(harness);
    else if (row.state === "install") void install(harness);
  };

  return {
    rows,
    ready: rows.filter((r) => r.state === "ready"),
    act,
    choosing,
    closeChoice: () => setChoosing(null),
    signInLogin: (harness) => {
      setChoosing(null);
      void signIn(harness);
    },
    saveKey,
  };
}

/// How to sign an agent in, asked before its card's sign-in: the Agents page's
/// choice between the agent's own login and an API key, labels only.
export function AgentMethodDialog({ setup, layer }: { setup: AgentSetup; layer?: string }) {
  const harness = setup.choosing;
  const choices = useSignInChoices(harness);
  const [pick, setPick] = useState<KeyPick>(NO_KEY);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setPick(NO_KEY);
    setError(null);
  }, [harness]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!harness) return;
    if (!pick.method) return setup.signInLogin(harness);
    if (!keyReady(choices, pick) || busy) return;
    setBusy(true);
    setError(null);
    setup
      .saveKey(harness, pick.provider, pick.method.id, pick.key.trim())
      .then(setup.closeChoice, (err) => setError(String(err)))
      .finally(() => setBusy(false));
  };

  return (
    <Dialog open={!!harness} onOpenChange={(open) => !open && setup.closeChoice()}>
      <DialogContent showClose className={cn("sm:max-w-100", layer)} overlayClassName={layer}>
        <DialogHeader>
          <DialogTitle>Sign in to {harness ? agentLabel(harness) : ""}</DialogTitle>
        </DialogHeader>
        <form onSubmit={submit} className="flex flex-col gap-3">
          <SignInChoice choices={choices} pick={pick} onPick={setPick} />
          {error && <p className="text-ui break-words text-destructive">{error}</p>}
          <div className="flex items-center justify-end gap-2">
            <Button type="button" variant="outline" onClick={setup.closeChoice}>
              Cancel
            </Button>
            <Button type="submit" disabled={!!pick.method && (!keyReady(choices, pick) || busy)}>
              {busy && <Spinner className="size-3.5" />}
              {pick.method ? "Save" : "Sign in"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export type GithubSetup = {
  state: SetupState;
  error: string | null;
  act: () => void;
  /// The in-app sign-in is open.
  signingIn: boolean;
  closeSignIn: (signedIn: boolean, failure?: unknown) => void;
  signInFailed: (failure: unknown) => void;
};

/// `gh` on this machine, installed and signed in, read the way Settings reads
/// it and read again whenever the window comes back from a terminal or a
/// browser.
export function useGithubSetup(): GithubSetup {
  const [known, setKnown] = useState<SetupState>("checking");
  const [doing, setDoing] = useState<{ state: SetupState; error?: string } | null>(null);
  const [signingIn, setSigningIn] = useState(false);
  const signInStarted = useRef(false);

  /// Reads gh again and answers what it found.
  const read = useCallback(async (): Promise<SetupState> => {
    const found = await invoke<boolean>("recheck_gh", {}, LOCAL).catch(() => false);
    if (!found) {
      setKnown("install");
      return "install";
    }
    // A failed install finished by hand in a terminal is found here.
    setDoing((d) => (d?.state === "failed" ? null : d));
    const view = await invoke<IntegrationsView>("get_integrations", {}, LOCAL).catch(() => null);
    const next = view?.github ? "ready" : "signin";
    setKnown(next);
    return next;
  }, []);

  useEffect(() => {
    void read();
    return onFocusChange((focused) => focused && void read());
  }, [read]);

  useEffect(() => {
    if (known !== "ready" || !signInStarted.current) return;
    signInStarted.current = false;
    trackOnboarding("github_sign_in", "done");
  }, [known]);

  const signIn = () => {
    signInStarted.current = true;
    trackOnboarding("github_sign_in", "shown");
    setDoing({ state: "signing" });
    if (GH_IN_APP) return setSigningIn(true);
    invoke("run_gh_login", { server: null }, LOCAL).catch((err) => {
      setDoing(null);
      signInStarted.current = false;
      trackOnboarding("github_sign_in", "failed", failureOf(err), err);
    });
  };

  const signInFailed = (failure: unknown) => trackOnboarding("github_sign_in", "failed", failureOf(failure), failure);

  const closeSignIn = (signedIn: boolean, failure?: unknown) => {
    setSigningIn(false);
    if (signedIn) {
      void read().then(() => setDoing(null));
      return;
    }
    setDoing(null);
    signInStarted.current = false;
    if (failure === undefined) trackOnboarding("github_sign_in", "failed", { reason: "cancelled" });
    else signInFailed(failure);
  };

  /// The install in a terminal: sudo can ask for the password there, and
  /// winget shows its progress. GitHub's page where there is no terminal
  /// route, or on a Mac without Homebrew.
  const installByHand = () => {
    if (IS_MAC) return void openUrl(GH_PAGE);
    invoke("install_gh_in_terminal", {}, LOCAL).catch(() => void openUrl(GH_PAGE));
  };

  const state = known === "ready" || !doing ? known : doing.state;

  const act = () => {
    if (state === "signin" || state === "signing") signIn();
    else if (state === "failed") installByHand();
    else if (state === "install") {
      trackOnboarding("github_install", "shown");
      setDoing({ state: "installing" });
      invoke<boolean>("install_gh", {}, LOCAL)
        .then(async (found) => {
          const now = await read();
          if (found) {
            trackOnboarding("github_install", "done");
            // A gh reinstalled over a login it kept is ready as it stands.
            if (now === "ready") setDoing(null);
            else signIn();
          } else {
            trackOnboarding("github_install", "failed", { reason: "not_found" });
            setDoing({ state: "failed", error: "GitHub CLI installed, but Dray can't find it" });
          }
        })
        .catch((err) => {
          const error = String(err);
          trackOnboarding("github_install", "failed", failureOf(err), err);
          if (error === "cancelled") setDoing(null);
          else if (error === "no-brew" || error === "no-installer") {
            setDoing(null);
            void openUrl(GH_PAGE);
          } else if (error === "no-privilege") {
            setDoing({ state: "failed", error: "Finish the install in the terminal" });
            installByHand();
          } else setDoing({ state: "failed", error });
        });
    }
  };

  return { state, error: doing?.error ?? null, act, signingIn, closeSignIn, signInFailed };
}

const GH_PAGE = "https://cli.github.com";
const GIT_PAGE = "https://git-scm.com/downloads/win";
