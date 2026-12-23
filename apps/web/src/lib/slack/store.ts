/// What Dray keeps for Slack: ids, sealed tokens and settings, never a
/// message. The tables are in apps/desktop/SLACK-PLAN.md and not made yet, so
/// `MemoryStore` is the only store there is. No `@/` imports in this folder
/// bar `wire.ts` and `access.ts`, so `node --test` can load it as is.

export type Workspace = {
  team: string;
  name: string;
  orgId: string;
  addedBy: string;
  /// Dray's own Slack user there.
  botUser: string;
  /// Sealed.
  token: string;
};

export type Person = { team: string; user: string; userId: string };

export type Model = { id: string; label: string };
export type Agent = { id: string; label: string; models: Model[] };
export type Bot = { id: string; name: string };

/// What a machine says of itself when Slack is turned on there.
export type Registered = {
  serverId: string;
  address: string;
  /// Sealed. The machine made it, and knows the site by it.
  key: string;
  bots: Bot[];
  projects: string[];
  agents: Agent[];
};

/// A default, each part on its own. `machine` and `to.machine` are server ids.
export type Picks = {
  to?: "task" | { machine: string; bot: string };
  machine?: string;
  project?: string;
  agent?: string;
  model?: string;
  effort?: string;
};

/// Whose default it is. No `userId` is everybody's, no `channel` everywhere.
export type Scope = { team: string; userId?: string; channel?: string };

export type ThreadId = { team: string; channel: string; thread: string };

export type Thread = ThreadId & {
  serverId: string;
  /// Whether the machine has taken a message from here, so the thread is its.
  taken: boolean;
  /// The last message its machine has been given, by Slack's id.
  readTo: string | null;
  /// A mention its machine has not answered: which, whose, and the message
  /// holding the Start button. The words themselves stay in Slack.
  waiting: { ts: string; user: string; post: string; back: boolean } | null;
  usedAt: number;
};

export interface Store {
  workspace(team: string): Promise<Workspace | null>;
  putWorkspace(workspace: Workspace): Promise<void>;
  /// With everything that belongs to it.
  dropWorkspace(team: string): Promise<void>;
  person(team: string, user: string): Promise<Person | null>;
  personOf(team: string, userId: string): Promise<Person | null>;
  /// One Slack person and one Dray account each way in a workspace: whatever
  /// either was connected to there goes.
  putPerson(person: Person): Promise<void>;
  dropPerson(team: string, userId: string): Promise<void>;
  machine(serverId: string): Promise<Registered | null>;
  putMachine(machine: Registered): Promise<void>;
  dropMachine(serverId: string): Promise<void>;
  picks(scope: Scope): Promise<Picks>;
  putPicks(scope: Scope, picks: Picks): Promise<void>;
  thread(id: ThreadId): Promise<Thread | null>;
  putThread(thread: Thread): Promise<void>;
  dropThread(id: ThreadId): Promise<void>;
  /// Threads whose machine has a mention waiting.
  waiting(serverId: string): Promise<Thread[]>;
  dropThreadsBefore(usedAt: number): Promise<void>;
}

const threadKey = (t: ThreadId) => `${t.team}/${t.channel}/${t.thread}`;
const scopeKey = (s: Scope) => `${s.team}/${s.userId ?? ""}/${s.channel ?? ""}`;

/// Every store holds copies, so nothing changes in it but by a `put`.
export class MemoryStore implements Store {
  private workspaces = new Map<string, Workspace>();
  private people = new Map<string, Person>();
  private machines = new Map<string, Registered>();
  private defaults = new Map<string, Picks>();
  private threads = new Map<string, Thread>();

  private get<T>(from: Map<string, T>, key: string): T | null {
    const found = from.get(key);
    return found === undefined ? null : structuredClone(found);
  }

  async workspace(team: string) {
    return this.get(this.workspaces, team);
  }
  async putWorkspace(workspace: Workspace) {
    this.workspaces.set(workspace.team, structuredClone(workspace));
  }
  async dropWorkspace(team: string) {
    this.workspaces.delete(team);
    for (const held of [this.people, this.defaults, this.threads]) {
      for (const key of held.keys()) if (key.startsWith(`${team}/`)) held.delete(key);
    }
  }
  async person(team: string, user: string) {
    return this.get(this.people, `${team}/${user}`);
  }
  async personOf(team: string, userId: string) {
    const found = [...this.people.values()].find((p) => p.team === team && p.userId === userId);
    return found ? structuredClone(found) : null;
  }
  async putPerson(person: Person) {
    await this.dropPerson(person.team, person.userId);
    this.people.set(`${person.team}/${person.user}`, structuredClone(person));
  }
  async dropPerson(team: string, userId: string) {
    for (const [key, p] of this.people) if (p.team === team && p.userId === userId) this.people.delete(key);
  }
  async machine(serverId: string) {
    return this.get(this.machines, serverId);
  }
  async putMachine(machine: Registered) {
    this.machines.set(machine.serverId, structuredClone(machine));
  }
  async dropMachine(serverId: string) {
    this.machines.delete(serverId);
  }
  async picks(scope: Scope) {
    return this.get(this.defaults, scopeKey(scope)) ?? {};
  }
  async putPicks(scope: Scope, picks: Picks) {
    this.defaults.set(scopeKey(scope), structuredClone(picks));
  }
  async thread(id: ThreadId) {
    return this.get(this.threads, threadKey(id));
  }
  async putThread(thread: Thread) {
    this.threads.set(threadKey(thread), structuredClone(thread));
  }
  async dropThread(id: ThreadId) {
    this.threads.delete(threadKey(id));
  }
  async waiting(serverId: string) {
    return [...this.threads.values()].filter((t) => t.serverId === serverId && t.waiting).map((t) => structuredClone(t));
  }
  async dropThreadsBefore(usedAt: number) {
    for (const [key, t] of this.threads) if (t.usedAt < usedAt) this.threads.delete(key);
  }
}
