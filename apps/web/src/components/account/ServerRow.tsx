"use client";

import { Ellipsis, Server } from "lucide-react";
import { useState, useTransition } from "react";

import { renameServer, unlinkServer } from "@/app/app/[slug]/servers/actions";
import { Dropdown, MENU_ITEM } from "@/components/site/Dropdown";
import { BODY_LARGE, DANGER, ERROR, INPUT, PRIMARY, SECONDARY, SMALL, SURFACE } from "@/components/site/ui";

/// One linked server. Owners and admins rename it in place or unlink it from
/// its menu; unlinking asks once more on the row.
export function ServerRow({
  server,
  canManage,
}: {
  server: { id: string; name: string; linked: string; online: boolean; seen: string };
  canManage: boolean;
}) {
  const [mode, setMode] = useState<"view" | "rename" | "unlink">("view");
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  const run = (action: () => Promise<string | null>, after?: () => void) =>
    start(async () => {
      const problem = await action();
      setError(problem);
      if (!problem) after?.();
    });

  return (
    <li className={SURFACE}>
      <div className="flex min-h-18 items-center gap-4 py-3 pr-4 pl-6">
        <Server aria-hidden size={20} className="shrink-0 text-site-muted" />
        {mode === "rename" ? (
          <form
            className="flex flex-1 gap-2"
            action={(form) => run(() => renameServer(server.id, String(form.get("name"))), () => setMode("view"))}
          >
            <input name="name" defaultValue={server.name} autoFocus maxLength={80} className={INPUT} aria-label="Server name" />
            <button type="submit" disabled={pending} className={PRIMARY}>
              Save
            </button>
            <button type="button" onClick={() => setMode("view")} className={SECONDARY}>
              Cancel
            </button>
          </form>
        ) : (
          <>
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <p className={`truncate ${BODY_LARGE}`}>{server.name}</p>
              <p className={`truncate text-site-muted ${SMALL}`}>{server.linked}</p>
            </div>
            {mode === "unlink" ? (
              <div className="flex shrink-0 gap-2">
                <button type="button" onClick={() => setMode("view")} className={SECONDARY}>
                  Cancel
                </button>
                <button type="button" disabled={pending} onClick={() => run(() => unlinkServer(server.id))} className={DANGER}>
                  Unlink {server.name}
                </button>
              </div>
            ) : (
              <>
                <div className="flex shrink-0 items-center gap-2 max-sm:hidden sm:w-40">
                  <span className={`size-2 shrink-0 rounded-full ${server.online ? "bg-site-online" : "bg-site-text/30"}`} />
                  <span className={`${SMALL} ${server.online ? "text-site-text" : "text-site-muted"}`}>
                    {server.online ? "Online" : server.seen}
                  </span>
                </div>
                {canManage ? (
                  <Dropdown
                    label={`${server.name} actions`}
                    align="right"
                    panelClassName="w-44"
                    className="flex size-8 items-center justify-center rounded-md text-site-muted transition-colors hover:bg-site-surface hover:text-site-text"
                    trigger={<Ellipsis aria-hidden size={16} />}
                  >
                    <button type="button" onClick={() => setMode("rename")} className={MENU_ITEM}>
                      Rename
                    </button>
                    <button type="button" onClick={() => setMode("unlink")} className={`${MENU_ITEM} text-[#FF7A7A]! light:text-[#D93636]!`}>
                      Unlink
                    </button>
                  </Dropdown>
                ) : (
                  <span className="size-8 shrink-0" />
                )}
              </>
            )}
          </>
        )}
      </div>
      {error && <p className={`px-6 pb-3 ${ERROR}`}>{error}</p>}
    </li>
  );
}
