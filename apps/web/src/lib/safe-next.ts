/// Only a path on this site, so a crafted `?next=` can't send a fresh
/// sign-in somewhere else. `//host` is a path to the browser's eye too, and
/// so is one with a tab or newline in it, which browsers drop.
export function safeNext(next: string | string[] | undefined): string {
  return typeof next === "string" && /^\/(?![/\\])[^\t\r\n]*$/.test(next) ? next : "/app";
}
