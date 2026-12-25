// The webview's own failures, reported by *where* they broke, never by what
// they said: a message or a stack's URL can carry a path, a project or a name,
// so only frames of our own bundle and closed codes leave. The server filters
// both again (script_errors.rs).

import { invoke, LOCAL } from "@/lib/transport";

/// Where the bundle is served from: `tauri://localhost` on macOS and Linux,
/// `http://tauri.localhost` on Windows' WebView2 (`https` with
/// `useHttpsScheme`). A dev build's Vite URL matches none, so it reports no
/// frames.
const BUNDLE = /(?:tauri:\/\/localhost|https?:\/\/tauri\.localhost)\/assets\/([\w.-]+\.js):(\d+):(\d+)/;

/// A function name, as V8 (`at Foo.bar (`) and WebKit or Firefox (`bar@`)
/// spell it ahead of the URL. Anything else is left out rather than cleaned.
const NAME = /^\s*(?:at\s+)?(?:async\s+|new\s+)?([\w$.]{1,60})(?:\s+\[as [\w$]+\])?\s*[@(]/;

/// A stack, or React's component stack, cut to `name@bundle.js:line:col`
/// frames of our own bundle: at most eight, anything pointing elsewhere dropped.
export function ownFrames(stack: string): string[] {
  const frames: string[] = [];
  for (const line of stack.split("\n")) {
    const at = BUNDLE.exec(line);
    if (!at) continue;
    const name = NAME.exec(line.slice(0, at.index))?.[1] ?? "";
    frames.push(`${name}@${at[1]}:${at[2]}:${at[3]}`);
    if (frames.length === 8) break;
  }
  return frames;
}

export type Thrown =
  | "error"
  | "type_error"
  | "range_error"
  | "reference_error"
  | "syntax_error"
  | "uri_error"
  | "eval_error"
  | "aggregate_error"
  | "dom_exception"
  | "other_error"
  | "string"
  | "other";

const BUILT_IN: Record<string, Thrown> = {
  Error: "error",
  TypeError: "type_error",
  RangeError: "range_error",
  ReferenceError: "reference_error",
  SyntaxError: "syntax_error",
  URIError: "uri_error",
  EvalError: "eval_error",
  AggregateError: "aggregate_error",
};

/// What was thrown, by its built-in class alone.
export function thrownKind(value: unknown): Thrown {
  if (typeof value === "string") return "string";
  if (typeof DOMException !== "undefined" && value instanceof DOMException) return "dom_exception";
  if (value instanceof Error) return BUILT_IN[value.constructor?.name] ?? "other_error";
  return "other";
}

function stackOf(value: unknown): string {
  const stack = (value as { stack?: unknown } | null)?.stack;
  return typeof stack === "string" ? stack : "";
}

/// Signatures already reported this run: a handler that throws on every
/// click is one failure, not one per click.
const reported = new Set<string>();

/// Which command rejected with which text, for the last few failures. A
/// rejected `invoke` carries a bare string and no stack, so this is the only
/// way an uncaught one can say where it came from. Kept here, never sent.
/// `null` marks a text two commands rejected with: "lost the connection"
/// fails every call out at once, and naming either could name the wrong one.
const rejectedBy = new Map<string, string | null>();

type ScriptError = { kind: "uncaught" | "rejection"; thrown: Thrown; frames: string[]; command: string | null };

/// What an uncaught throw or rejection reports, or `null` for one not worth a
/// report: an `error` event with nothing thrown and no frame of ours, which is
/// a ResizeObserver notice or a script of somebody else's.
export function scriptError(kind: ScriptError["kind"], value: unknown, at?: { filename?: string; lineno?: number; colno?: number }): ScriptError | null {
  let frames = ownFrames(stackOf(value));
  if (!frames.length && at?.filename) frames = ownFrames(`${at.filename}:${at.lineno ?? 0}:${at.colno ?? 0}`);
  if (kind === "uncaught" && value == null && !frames.length) return null;
  if (isSignedOut(value)) return null;
  const command = typeof value === "string" ? (rejectedBy.get(value) ?? null) : null;
  return { kind, thrown: thrownKind(value), frames, command };
}

function reportScriptError(error: ScriptError | null) {
  if (!error) return;
  const signature = `${error.kind}/${error.thrown}/${error.command ?? ""}/${error.frames.join(",")}`;
  if (reported.has(signature)) return;
  reported.add(signature);
  void invoke("track_script_error", error, LOCAL).catch(() => {});
}

/// Listens for throws and rejections nothing caught. Once, for the process:
/// render crashes are the crash screen's, which React does not pass on here.
export function startScriptErrorReports() {
  window.addEventListener("error", (e) => reportScriptError(scriptError("uncaught", e.error, e)));
  window.addEventListener("unhandledrejection", (e) => reportScriptError(scriptError("rejection", e.reason)));
}

/// Calls whose failure is worth knowing about: a send, a bot, a project, the
/// cloud, a server, a sign-in, an upload. Polls and reads that fail quietly on
/// purpose stay out, or the report would be mostly noise.
const REPORTED = new Set([
  "send_msg",
  "fork_session",
  "start_pr_session",
  "switch_agent",
  "create_bot",
  "start_bot",
  "edit_bot",
  "send_issue_to_bot",
  "bot_task_reply",
  "add_project",
  "clone_github_repo",
  "merge_pr",
  "cloud_api",
  "cloud_info",
  "start_cloud_machine",
  "drop_cloud_machine",
  "save_cloud_transcript",
  "cloud_transcript",
  "resume_boat",
  "extend_boat",
  "add_server",
  "add_ssh_server",
  "install_on_server",
  "update_server",
  "account_sign_in_start",
  "org_link_start",
  "upload_attachment",
  "paste_attachments",
]);

/// What a Cloud call rejects with while nobody is signed in to Dray.
export const SIGNED_OUT = "signed_out";
/// The same from a Cloud machine command, in `servers.rs`'s words (`NO_SIGN_IN`).
const NO_SIGN_IN = "Sign in to Dray to run tasks on Cloud.";

/// Whether a call failed only for want of a Dray account, which a reader may
/// choose not to have: never reported as an error.
const isSignedOut = (error: unknown): boolean => error === SIGNED_OUT || error === NO_SIGN_IN;

export type CallFailure =
  | "unreachable"
  | "timeout"
  | "unknown_command"
  | "http_4xx"
  | "http_5xx"
  | "ipc"
  | "refused";

/// A rejection's closed class, or `null` for one the caller asked for or a
/// reader not signed in to Dray.
export function callFailure(error: unknown): CallFailure | null {
  if (typeof error !== "string") return "ipc";
  if (error === "cancelled" || isSignedOut(error)) return null;
  if (error.startsWith("unknown command")) return "unknown_command";
  const status = /\banswered (\d)\d\d\b|\bstatus (client|server) error\b/.exec(error);
  if (status) return status[1] === "5" || status[2] === "server" ? "http_5xx" : "http_4xx";
  if (/didn't answer in time|didn't come back in time|timed out|took too long/i.test(error)) return "timeout";
  if (/lost the connection to|is not connected|connection closed before|no server named|couldn't reach|error sending request/i.test(error)) return "unreachable";
  return "refused";
}

/// Reports a failed call on a path that matters, once per command and class a
/// run. A cloud call's path still names an org and a project, so the server
/// holds its once-per-route rule after cutting those out; this only keeps a
/// failing path from asking twice. Swallows its own failure: reporting must
/// never fail a call.
export function reportCallFailure(cmd: string, args: Record<string, unknown>, server: string, error: unknown) {
  if (typeof error === "string") {
    const before = rejectedBy.get(error);
    rejectedBy.delete(error);
    rejectedBy.set(error, before === undefined || before === cmd ? cmd : null);
    if (rejectedBy.size > 32) rejectedBy.delete(rejectedBy.keys().next().value!);
  }
  if (!REPORTED.has(cmd)) return;
  const failure = callFailure(error);
  if (!failure) return;
  const cloud = cmd === "cloud_api";
  const method = cloud && typeof args.method === "string" ? args.method : null;
  const path = cloud && typeof args.path === "string" ? args.path : null;
  const signature = `${cmd}/${failure}/${server !== LOCAL}/${method}/${path}`;
  if (reported.has(signature)) return;
  reported.add(signature);
  // `path` goes to this machine's server alone, which cuts every name out of
  // it before anything is sent.
  void invoke("track_call_failed", { command: cmd, class: failure, remote: server !== LOCAL, method, path }, LOCAL).catch(() => {});
}
