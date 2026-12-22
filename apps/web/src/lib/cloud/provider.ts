/// The seam between Dray Cloud's control plane and whoever rents it machines.
/// The control plane speaks only this; every provider-specific shape (ids,
/// labels, URLs, a quirk worked around) stays inside an implementation.

/// What the app reads a machine's state as. A provider maps its own states
/// onto these, and an unknown one onto `starting`, so the app keeps waiting
/// rather than giving up on a machine that may be fine.
export type State = "starting" | "running" | "stopping" | "stopped" | "error";

/// One Dray Cloud machine as the app receives it. `url` is dray-serve's
/// WebSocket, null until the provider has assigned the machine an address.
export type Machine = { id: string; state: State; url: string | null };

/// A file written into the machine's home before dray-serve starts.
export type File = { path: string; content: string };

/// What every machine is built with, fixed per deployment.
export type Plan = {
  /// The saved image a new machine starts from.
  image: string;
  /// dray-serve's port, which the provider exposes as `Machine.url`.
  port: number;
  /// Idle time before the provider pauses a machine; a busy heartbeat restarts it.
  idleSeconds: number;
};

/// A machine's size as the provider spells it.
export type Spec = { vcpus: number; memMiB: number };

/// What one create may set apart from the plan: the image a project's base was
/// saved as, a size, and the `/data` disk in GiB, where the provider sizes it.
export type CreateOptions = { image?: string; spec?: Spec; diskGiB?: number };

export type Snapshot = { name: string; state: "saving" | "ready" | "failed"; error?: string };

/// A command's end. Output may be cut; `exitCode` is 124 on a timeout.
export type ExecResult = { exitCode: number; stdout: string; stderr: string };

/// Billable machine time inside `[since, until]`, as the provider meters it.
/// `running` says the meter is still moving, so the figure will grow.
export type Usage = { since: string; until: string; seconds: number; costUsd: number; running: boolean };

/// A provider's refusal or failure. `status` and `code` reach the client as
/// the HTTP answer, so a provider picks them for what they mean to the app:
/// 404 gone, 409 a state conflict, 429 a start limit, anything else 502.
export class ProviderError extends Error {
  // Plain fields, not parameter properties, which Node's type stripping refuses.
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

/// A machine provider, scoped to Dray Cloud: `list` and `get` never answer a
/// machine the same account made for anything else. Every call that acts on a
/// machine takes one `get` or `list` returned, so nothing outside that scope
/// can be acted on.
export interface Provider {
  readonly name: string;
  list(): Promise<Machine[]>;
  /// The Dray Cloud machine with this id, or null for any other id.
  get(id: string): Promise<Machine | null>;
  /// `tag`, an opaque value, is kept on the machine for `tagged` to find it
  /// by, and never copied to a fork. Files are written in order.
  create(files: File[], tag?: string, options?: CreateOptions): Promise<Machine>;
  /// The Dray Cloud machine created with `tag`, or null once it is gone.
  tagged(tag: string): Promise<Machine | null>;
  /// Stops the machine and keeps its disk.
  pause(m: Machine): Promise<Machine>;
  resume(m: Machine): Promise<Machine>;
  /// Deletes the machine and its disk for good.
  delete(m: Machine): Promise<void>;
  /// Restarts the idle clock, so a busy machine is not paused under a turn.
  keepAwake(m: Machine): Promise<void>;
  /// Saves the machine's disk under `name`, which a later plan's `image` can name.
  snapshot(m: Machine, name: string): Promise<Snapshot>;
  /// A new machine holding a copy of this one's disk.
  fork(m: Machine): Promise<Machine>;
  usage(m: Machine, window?: { since?: string; until?: string }): Promise<Usage>;
  /// The snapshot saved under `name`, or null where there is none. Optional:
  /// without it a snapshot still saving is taken as saved.
  savedSnapshot?(name: string): Promise<Snapshot | null>;
  /// Shuts the machine down, nothing kept in memory, which a snapshot of its
  /// disk needs where `pause` keeps memory. Optional, like `exec`.
  stop?(m: Machine): Promise<Machine>;
  /// Runs `argv` with no shell as the machine's user, in its home, and waits
  /// for it. Optional: a provider without it cannot build a project's base.
  exec?(m: Machine, argv: string[], opts?: { stdin?: string; timeoutSeconds?: number }): Promise<ExecResult>;
  /// The sizes this account may create, or null where the provider names none
  /// and takes any.
  sizes?(): Promise<Spec[] | null>;
  /// Where the newest snapshot saved under `name` stands, null where none is.
  snapshotState?(name: string): Promise<Snapshot["state"] | null>;
  /// Deletes every snapshot saved under `name`. None there answers the same.
  deleteSnapshot?(name: string): Promise<void>;
  /// Grows the machine's `/data` disk to `gib`, while it runs where it can.
  resizeDisk?(m: Machine, gib: number): Promise<void>;
}
