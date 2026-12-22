import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";
import { invoke, listen, LOCAL, splitPath, type ServerId } from "@/lib/transport";

/// The most a remote server takes per attachment — `MAX_UPLOAD_BYTES` in
/// attachments.rs, stated again so a tile refuses before a byte moves.
export const MAX_UPLOAD_BYTES = 100 * 1024 * 1024;

/// How long a new task stays on a remote server before its files go over, so
/// switching past several projects sends them to none of the ones passed.
export const UPLOAD_DWELL_MS = 1000;

/// One file on its way to a remote server. A remote session cannot read a path
/// on this Mac, so a pinned attachment is sent over at once and the send names
/// the server's copy, `path`, instead.
export type Upload = {
  sent: number;
  total: number;
  path: string | null;
  error: string | null;
};

type Entry = Upload & { id: string; done: Promise<string> };

/// Keyed on server and local path, so a tile and the send that carries it find
/// one upload.
const uploads = new Map<string, Entry>();
/// Server and the path a copy landed at → the file here it was made from. Paths
/// alone, so kept for good.
const originals = new Map<string, string>();
/// Provisional prompt id → the uploads its send is waiting on.
const waiting = new Map<string, string[]>();
const { emit, subscribe } = channel<void>();

const keyOf = (server: ServerId, path: string) => `${server}\n${path}`;

/// One id per transfer, its key plus a count, so a file forgotten and pinned
/// again mid-upload is two transfers rather than one.
let transfers = 0;

/// Writes to transfer `id`'s entry, unless it was forgotten or replaced since:
/// a transfer still running after its tile went must not report for the one
/// that took its place.
function patch(id: string, change: Partial<Upload>) {
  const key = id.slice(0, id.lastIndexOf("\n"));
  const entry = uploads.get(key);
  if (entry?.id !== id) return;
  uploads.set(key, { ...entry, ...change });
  emit();
}

let listening = false;

/// Sends `path` to `server` unless it is already on its way or there, and
/// answers where it lands. A failed upload starts over, so the send retries
/// whatever a dropped connection lost.
export function upload(server: ServerId, path: string, size: number): Promise<string> {
  // Already that server's own copy, qualified as such: a prompt queued there
  // by another client and cancelled here. Nothing on this Mac to send.
  const own = splitPath(path);
  if (own.server !== LOCAL) {
    return own.server === server
      ? Promise.resolve(own.path)
      : Promise.reject(new Error("This file is on another server."));
  }
  const key = keyOf(server, path);
  const current = uploads.get(key);
  if (current && !current.error) return current.done;

  if (!listening) {
    listening = true;
    void listen<{ id: string; sent: number; total: number }>("upload_progress", ({ payload }) =>
      patch(payload.id, { sent: payload.sent, total: payload.total }),
    );
  }

  const id = `${key}\n${++transfers}`;
  const done =
    size > MAX_UPLOAD_BYTES
      ? Promise.reject(new Error("Over 100MB, the most a remote server takes."))
      : invoke<string>("upload_attachment", { server, path, id }, LOCAL);
  const settled = done.then(
    (landed) => {
      originals.set(keyOf(server, landed), path);
      patch(id, { sent: size, path: landed });
      return landed;
    },
    (e: unknown) => {
      patch(id, { error: e instanceof Error ? e.message : String(e) });
      throw e;
    },
  );
  // A tile starts this and never awaits it; the failure is drawn, not thrown.
  settled.catch(() => {});
  uploads.set(key, { id, sent: 0, total: size, path: null, error: null, done: settled });
  emit();
  return settled;
}

/// Keeps every pinned file uploading: starts each one with no upload, now and
/// whenever one is forgotten — a send elsewhere may forget a file this tray
/// still holds. A failed one is left for the send to retry, or a file that
/// cannot go over would be retried on every emit. `files` is read at each
/// start rather than captured, since a tile taken off forgets its upload before
/// the tray re-renders, and a captured list would start it straight back up.
/// Nothing is sent for the first `wait` ms, bar a file over the cap, which moves
/// no bytes and whose tile must say why Send does nothing. Answers the stop.
export function keepUploading(
  server: ServerId,
  files: () => { path: string; size: number }[],
  wait = 0,
): () => void {
  let holding = wait > 0;
  const start = () => {
    for (const file of files()) {
      if (holding && file.size <= MAX_UPLOAD_BYTES) continue;
      if (!uploads.has(keyOf(server, file.path))) void upload(server, file.path, file.size);
    }
  };
  start();
  const timer = holding
    ? setTimeout(() => {
        holding = false;
        start();
      }, wait)
    : undefined;
  const unsubscribe = subscribe(start);
  return () => {
    clearTimeout(timer);
    unsubscribe();
  };
}

/// Drops these files' uploads, so each is read and sent again the next time it
/// is pinned — as it is attached, after a send has used it, or once a tile is
/// taken off. Kept, a file edited and attached again would go over as it was the
/// first time. On every server, since a new task's files follow it from project to project and can
/// have gone to several.
export function forget(paths: string[]) {
  const gone = new Set(paths);
  for (const key of uploads.keys()) {
    if (gone.has(key.slice(key.indexOf("\n") + 1))) uploads.delete(key);
  }
  emit();
}

/// The file on this machine that `path`, a copy on `server`, was uploaded from,
/// or `undefined` for a copy this app did not make.
export const originalOf = (server: ServerId, path: string): string | undefined => originals.get(keyOf(server, path));

/// Draws `eventId`'s bubble as waiting on these uploads until `stopWaiting`.
export function waitFor(eventId: string, server: ServerId, paths: string[]) {
  waiting.set(eventId, paths.map((path) => keyOf(server, path)));
  emit();
}

export function stopWaiting(eventId: string) {
  if (waiting.delete(eventId)) emit();
}

/// One tile's upload, or `undefined` where nothing has been sent for it.
export function useUpload(server: ServerId, path: string): Upload | undefined {
  const entry = useSyncExternalStore(subscribe, () => uploads.get(keyOf(server, path)));
  // A server's own copy is there already, which `upload` never records.
  const own = splitPath(path);
  return own.server === server ? { sent: 0, total: 0, path: own.path, error: null } : entry;
}

/// How far a send held on its uploads has got, 0–1 by bytes, or `null` for a
/// prompt not held.
export function useSendProgress(eventId: string): number | null {
  return useSyncExternalStore(subscribe, () => {
    const keys = waiting.get(eventId);
    if (!keys) return null;
    let sent = 0;
    let total = 0;
    for (const key of keys) {
      const entry = uploads.get(key);
      sent += entry?.sent ?? 0;
      total += entry?.total ?? 0;
    }
    return total ? sent / total : 0;
  });
}
