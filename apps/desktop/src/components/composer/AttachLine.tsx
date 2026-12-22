import { useState } from "react";

import AgentSignIn from "@/components/AgentSignIn";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { attachSlug, blocksClone, repoAccess, useCloning, useRepoAccess } from "@/lib/repoAccess";
import { serverName } from "@/lib/servers";
import { invoke, serverOfPath } from "@/lib/transport";

/// Under the new-task composer while the picked machine lacks the project:
/// that a send adds it there, the clone while it runs, or why that machine's
/// GitHub can't reach the repo, with its sign-in. `App` reads [`blocksClone`]
/// off the same answer to hold the send.
export default function AttachLine({ pick, name }: { pick: string; name: string }) {
  const server = serverOfPath(pick);
  const slug = attachSlug(pick);
  const access = useRepoAccess(server, slug);
  const cloning = useCloning() === pick;
  const [signingIn, setSigningIn] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const machine = serverName(server);
  if (!slug) return null;

  if (cloning) {
    return (
      <Line>
        <Spinner className="size-3 shrink-0" />
        <span className="min-w-0 truncate">Adding {name} to {machine}…</span>
      </Line>
    );
  }

  if (!blocksClone(access)) return <Line><span className="min-w-0 truncate">Sending adds {name} to {machine}</span></Line>;

  const install = async () => {
    setInstalling(true);
    setFailed(null);
    try {
      if (!(await invoke<boolean>("install_gh", {}, server))) setFailed("Install found no gh");
    } catch (e) {
      setFailed(String(e));
    } finally {
      setInstalling(false);
      void repoAccess(server, slug, true);
    }
  };

  const noCli = access?.kind === "no_cli";
  return (
    <Line strong>
      <span className="min-w-0 truncate" title={failed ?? undefined}>
        {failed
          ? `Couldn't install GitHub CLI on ${machine}`
          : noCli
            ? `${machine} has no GitHub CLI`
            : access?.kind === "not_authenticated"
              ? `GitHub isn't signed in on ${machine}`
              : `${machine}'s GitHub can't reach ${slug}`}
      </span>
      <Button
        type="button"
        variant="ghost"
        size="xs"
        // Out of the row's height, so the hint row holds still as lines trade places.
        className="-my-1"
        disabled={installing}
        onClick={() => (noCli ? void install() : setSigningIn(true))}
      >
        {installing && <Spinner className="size-3" />}
        {noCli ? (installing ? "Installing…" : "Install GitHub CLI") : "Sign in to GitHub"}
      </Button>
      <AgentSignIn
        server={server}
        agent={signingIn ? "gh" : null}
        onClose={() => {
          setSigningIn(false);
          void repoAccess(server, slug, true);
        }}
      />
    </Line>
  );
}

function Line({ children, strong = false }: { children: React.ReactNode; strong?: boolean }) {
  return (
    <div className={`flex min-w-0 items-center gap-1 text-ui ${strong ? "text-muted-foreground" : "text-muted-foreground/60"}`}>
      {children}
    </div>
  );
}
