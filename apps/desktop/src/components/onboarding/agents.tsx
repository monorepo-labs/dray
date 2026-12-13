import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";

import { useAgentAccounts } from "@/hooks/useAgentAccounts";
import { rereadAgentAvailability } from "@/hooks/useAgentAvailability";
import { onboardingFailure, trackOnboarding } from "@/lib/analytics";
import { type SignInAgent, signInOf } from "@/lib/cloudBots";
import { onFocusChange } from "@/lib/focus";
import { AGENT_LABELS, HARNESS_ORDER } from "@/lib/model";
import { IS_MAC, IS_WINDOWS } from "@/lib/platform";
import { invoke, LOCAL } from "@/lib/transport";
import type { AuthOption, Harness, IntegrationsView } from "@/types/events";

export type SetupState = "checking" | "ready" | "signin" | "install" | "installing" | "signing" | "failed";

export type SetupRow = { harness: Harness; label: string; state: SetupState; error: string | null };

/// Off a Mac, sign-ins run inside the app ([AgentSignIn]) rather than in a
/// terminal: Windows' terminal route needs Git Bash, which a fresh machine
/// lacks, and a terminal started from Dray has Dray's `PATH`, which predates
/// the agent it just installed.
const IN_APP_SIGN_IN = !IS_MAC;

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
  /// The sign-in open in the app now, if any.
  signingIn: SignInAgent | null;
  closeSignIn: (signedIn: boolean) => void;
};

/// Every agent on this machine, read the way the Accounts tab reads them, plus
/// whatever onboarding is doing about each one right now.
export function useAgentSetup(): AgentSetup {
  const { agents, refresh } = useAgentAccounts("", LOCAL);
  // What this screen started, keyed by agent: the accounts read can't say
  // "installing", and a login in Terminal reads as signed out until it lands.
  const [doing, setDoing] = useState<Partial<Record<Harness, { state: SetupState; error?: string }>>>({});
  const [signingIn, setSigningIn] = useState<Harness | null>(null);
  // Installs handed to a terminal, looked for again when the window comes back.
  const inTerminal = useRef(new Set<Harness>());
  // Sign-ins started here, reported done once their agent reads signed in.
  const signInsStarted = useRef(new Set<Harness>());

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
    trackOnboarding("agent_sign_in", "shown", { harness });
    mark(harness, "signing");
    if (IN_APP_SIGN_IN) return setSigningIn(harness);
    const options = await invoke<AuthOption[]>("agent_auth_options", { harness, provider: null }, LOCAL).catch(() => []);
    // OpenCode 2 names no terminal sign-in without a provider; the app's own
    // picks one.
    if (!options.some((o) => o.command)) return setSigningIn(harness);
    const first = options.find((o) => o.command)!;
    await invoke("run_agent_login", { harness, provider: null, auth: first.id, cwd: "" }, LOCAL).catch(() => {
      mark(harness, null);
      signInsStarted.current.delete(harness);
      trackOnboarding("agent_sign_in", "failed", { harness, reason: "error" });
    });
  }, []);

  const closeSignIn = (signedIn: boolean) => {
    const harness = signingIn;
    setSigningIn(null);
    if (!harness) return;
    if (signedIn) {
      void refresh().then(() => mark(harness, null));
      return;
    }
    mark(harness, null);
    signInsStarted.current.delete(harness);
    trackOnboarding("agent_sign_in", "failed", { harness, reason: "cancelled" });
  };

  const rows = HARNESSES.map((harness): SetupRow => {
    const agent = agents?.find((a) => a.harness === harness);
    const signedIn = agent?.accounts.some((a) => a.state === "logged_in");
    const known: SetupState = !agent ? "checking" : !agent.installed ? "install" : signedIn ? "ready" : "signin";
    const now = doing[harness];
    // A sign-in that landed wins over "signing"; anything else this screen
    // started wins over the last read.
    const state = known === "ready" || !now ? known : now.state;
    return { harness, label: agent?.label ?? AGENT_LABELS[harness], state, error: now?.error ?? null };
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
      trackOnboarding("git_install", "failed", { reason: onboardingFailure(err) });
      mark(harness, "failed", `${AGENT_LABELS[harness]}${NEEDS_GIT}${err}`);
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
      trackOnboarding("agent_install", "failed", { harness, reason: onboardingFailure(err) });
      // curl's install could not ask for the password here; sudo can, in a terminal.
      if (String(err) === "no-privilege") return inTerminalInstall(harness);
      return mark(harness, "failed", String(err));
    }
    trackOnboarding("agent_install", "done", { harness });
    rereadAgentAvailability();
    await refresh();
    await signIn(harness);
  };

  const act = (harness: Harness) => {
    const row = rows.find((r) => r.harness === harness);
    if (!row) return;
    const installed = agents?.find((a) => a.harness === harness)?.installed;
    // A Git install that failed is tried again, not handed to the agent's own.
    const gitFailed = row.state === "failed" && !!row.error?.includes(NEEDS_GIT);
    if (row.state === "signin" || row.state === "signing" || (gitFailed && installed))
      void gitFirst(harness).then((ok) => (ok ? signIn(harness) : undefined));
    else if (gitFailed) void install(harness);
    else if (row.state === "failed" || (row.state === "install" && inTerminal.current.has(harness))) inTerminalInstall(harness);
    else if (row.state === "install") void install(harness);
  };

  return {
    rows,
    ready: rows.filter((r) => r.state === "ready"),
    act,
    signingIn: signingIn && signInOf(signingIn),
    closeSignIn,
  };
}

export type GithubSetup = {
  state: SetupState;
  error: string | null;
  act: () => void;
  /// The in-app sign-in is open.
  signingIn: boolean;
  closeSignIn: (signedIn: boolean) => void;
};

/// `gh` on this machine, installed and signed in, read the way Settings reads
/// it and read again whenever the window comes back from a terminal or a
/// browser.
export function useGithubSetup(): GithubSetup {
  const [known, setKnown] = useState<SetupState>("checking");
  const [doing, setDoing] = useState<{ state: SetupState; error?: string } | null>(null);
  const [signingIn, setSigningIn] = useState(false);
  const signInStarted = useRef(false);

  const read = useCallback(async () => {
    const found = await invoke<boolean>("recheck_gh", {}, LOCAL).catch(() => false);
    if (!found) return setKnown("install");
    // A failed install finished by hand in a terminal is found here.
    setDoing((d) => (d?.state === "failed" ? null : d));
    const view = await invoke<IntegrationsView>("get_integrations", {}, LOCAL).catch(() => null);
    setKnown(view?.github ? "ready" : "signin");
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
    if (IN_APP_SIGN_IN) return setSigningIn(true);
    invoke("run_gh_login", { server: null }, LOCAL).catch(() => {
      setDoing(null);
      signInStarted.current = false;
      trackOnboarding("github_sign_in", "failed", { reason: "error" });
    });
  };

  const closeSignIn = (signedIn: boolean) => {
    setSigningIn(false);
    if (signedIn) {
      void read().then(() => setDoing(null));
      return;
    }
    setDoing(null);
    signInStarted.current = false;
    trackOnboarding("github_sign_in", "failed", { reason: "cancelled" });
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
          await read();
          if (found) {
            trackOnboarding("github_install", "done");
            signIn();
          } else {
            trackOnboarding("github_install", "failed", { reason: "not_found" });
            setDoing({ state: "failed", error: "GitHub CLI installed, but Dray can't find it" });
          }
        })
        .catch((err) => {
          const error = String(err);
          trackOnboarding("github_install", "failed", { reason: onboardingFailure(err) });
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

  return { state, error: doing?.error ?? null, act, signingIn, closeSignIn };
}

const GH_PAGE = "https://cli.github.com";
