import { useEffect, useMemo, useState } from "react";

import { pathServer, useChatSession } from "@/hooks/useChatSession";
import type { FileClaim } from "@/lib/highlight";
import { mentionGuesses, sentFileClaims } from "@/lib/sentFiles";
import { displayPath, invoke, type ServerId } from "@/lib/transport";
import type { Attachment } from "@/types/events";

/// Which of the paths asked about are files, by server and paths. A message
/// scrolled back into view draws right at once.
const asked = new Map<string, Promise<ReadonlySet<string>>>();
const answered = new Map<string, ReadonlySet<string>>();

/// `read_attachments` because every server has it, however old, and it leaves
/// out any path that is no file.
function askWhichExist(key: string, paths: string[], server: ServerId): Promise<ReadonlySet<string>> {
  let ask = asked.get(key);
  if (!ask) {
    ask = invoke<Attachment[]>("read_attachments", { paths }, server).then((found) => {
      const real = new Set(found.map((file) => file.path));
      answered.set(key, real);
      return real;
    });
    // A server out of reach is asked again next time.
    ask.catch(() => asked.delete(key));
    asked.set(key, ask);
  }
  return ask;
}

/// The files `text` names that only its line or the disk can bound: see
/// [sentFiles.ts](../lib/sentFiles.ts).
export function useSentFiles(text: string, cwd: string | null): FileClaim[] {
  const server = pathServer(useChatSession());
  const guesses = useMemo(() => mentionGuesses(text, cwd), [text, cwd]);
  const key = guesses.length > 0 ? JSON.stringify([server, guesses.map((g) => g.readings.map((r) => r.path))]) : null;
  const [, setSettled] = useState<string | null>(null);

  useEffect(() => {
    if (!key || answered.has(key)) return;
    let live = true;
    askWhichExist(key, guesses.flatMap((g) => g.readings.map((r) => r.path)), server).then(
      () => live && setSettled(key),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [key, guesses, server]);

  const real = key ? answered.get(key) : undefined;
  return useMemo(() => sentFileClaims(text, guesses, (path) => real?.has(displayPath(path)) ?? false), [text, guesses, real]);
}
