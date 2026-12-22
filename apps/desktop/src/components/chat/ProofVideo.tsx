import { useEffect, useState } from "react";

import VideoPlayer from "@/components/chat/VideoPlayer";
import { basename } from "@/lib/format";
import { RECORDING } from "@/lib/mediaPath";
import { displayPath, fileSrc, invoke } from "@/lib/transport";
import type { FileBody } from "@/types/events";

/// Paths `read_file` let through to the player, by the path asked about: the
/// grant lasts the process, so a remount plays at once.
const admitted = new Map<string, Promise<string | null>>();

/// Asks `read_file` for `path`, which grants a video to the asset protocol
/// here and to `/file` on a remote server, and answers the path to play.
/// A refusal is not kept, so a file the agent writes later still plays.
function admit(path: string): Promise<string | null> {
  let read = admitted.get(path);
  if (!read) {
    read = invoke<FileBody>("read_file", { path }).then(
      (body) => (body.kind === "video" ? body.path : null),
      () => {
        admitted.delete(path);
        return null;
      },
    );
    admitted.set(path, read);
  }
  return read;
}

/// A video an agent named in its reply, anywhere on its machine, played where
/// it is named. `path` is qualified for the session's server. A recording
/// plays straight away, since both routes serve that folder; any other path is
/// granted first, the way the Files view opens one. A path holding no video
/// draws nothing.
export default function ProofVideo({ path, name }: { path: string; name?: string }) {
  const direct = RECORDING.test(displayPath(path));
  const [played, setPlayed] = useState<{ path: string; src: string } | null>(null);
  useEffect(() => {
    if (direct) return;
    let live = true;
    void admit(path).then((real) => live && real && setPlayed({ path, src: fileSrc(real) }));
    return () => {
      live = false;
    };
  }, [path, direct]);

  const src = direct ? fileSrc(path) : played?.path === path ? played.src : null;
  if (!src) return null;
  return <VideoPlayer src={src} name={name ?? basename(path)} />;
}
