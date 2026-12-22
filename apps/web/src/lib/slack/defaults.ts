import type { Agent, Bot, Picks } from "./store.ts";

/// A machine somebody may use, with what it registered.
export type Machine = { id: string; name: string; bots: Bot[]; projects: string[]; agents: Agent[] };

/// What the machine is told to do with a mention. A bot settles its own
/// project, agent and model; for a task, whatever is unset the machine picks.
export type To = { bot: string } | { project?: string; agent?: string; model?: string; effort?: string };

export const EFFORTS = ["low", "medium", "high", "xhigh", "max", "ultra"];

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/// The picks a message opens with, `web: …`, `Ops: …`, `vps, sonnet: …`, and
/// the rest of it. Every name before the colon must be one, or the colon was
/// just a colon.
export function said(words: string, machines: Machine[]): { picks: Picks; words: string } {
  const all = { picks: {}, words };
  const colon = words.indexOf(":");
  const comma = words.indexOf(",");
  const rest = words.slice(colon + 1).trim();
  if (colon > 0 && rest && !words.slice(0, colon).includes("\n")) {
    const picks: Picks = {};
    if (words.slice(0, colon).split(",").every((name) => take(picks, name, machines))) return { picks, words: rest };
  }
  // `Ops, ship it`: how one speaks to a bot, and to nothing else here.
  if (comma > 0) {
    const bot = findBot(words.slice(0, comma), machines);
    const rest = words.slice(comma + 1).trim();
    if (bot && rest) return { picks: { to: bot }, words: rest };
  }
  return all;
}

function findBot(name: string, machines: Machine[]) {
  for (const m of machines) {
    const bot = m.bots.find((b) => same(b.name, name));
    if (bot) return { machine: m.id, bot: bot.id };
  }
  return null;
}

/// Puts what `name` names into `picks`, or answers false.
function take(picks: Picks, name: string, machines: Machine[]): boolean {
  const bot = findBot(name, machines);
  if (bot) {
    picks.to = bot;
    return true;
  }
  // Naming any of these asks for a task, whatever a plain mention does here.
  const machine = machines.find((m) => same(m.name, name));
  const project = machines.flatMap((m) => m.projects).find((p) => same(p, name));
  const agents = machines.flatMap((m) => m.agents);
  const agent = agents.find((a) => same(a.id, name) || same(a.label, name));
  const model = agents.flatMap((a) => a.models).find((m) => same(m.id, name) || same(m.label, name));
  const effort = EFFORTS.find((e) => same(e, name));
  if (machine) picks.machine = machine.id;
  else if (project) picks.project = project;
  else if (agent) picks.agent = agent.id;
  else if (model) picks.model = model.id;
  else if (effort) picks.effort = effort;
  else return false;
  picks.to ??= "task";
  return true;
}

/// Where a mention goes. `layers` run from the most specific down, and each
/// setting is taken from the first that can be used: a bot or machine this
/// person can't reach, or an agent the machine lacks, is passed over.
/// `machines` are the person's, the one linked last first.
export function resolve(layers: Picks[], machines: Machine[]): { machine: Machine; to: To } | null {
  for (const { to } of layers) {
    if (to === "task") break;
    const machine = to && machines.find((m) => m.id === to.machine && m.bots.some((b) => b.id === to.bot));
    if (to && machine) return { machine, to: { bot: to.bot } };
  }

  // Each pick narrows the machines to those that can honour it, unless none can.
  let left = machines;
  const narrow = (fits: (m: Machine) => boolean) => {
    const kept = left.filter(fits);
    if (kept.length) left = kept;
    return kept.length > 0;
  };
  const task: { project?: string; agent?: string; model?: string; effort?: string } = {};
  const offers = (m: Machine, model: string) =>
    m.agents.find((a) => (!task.agent || a.id === task.agent) && a.models.some((o) => o.id === model));
  for (const { machine, project, agent, model, effort } of layers) {
    if (machine) narrow((m) => m.id === machine);
    if (project && !task.project && narrow((m) => m.projects.includes(project))) task.project = project;
    if (agent && !task.agent && narrow((m) => m.agents.some((a) => a.id === agent))) task.agent = agent;
    if (model && !task.model && narrow((m) => !!offers(m, model))) {
      task.model = model;
      task.agent ??= offers(left[0], model)?.id;
    }
    if (effort) task.effort ??= effort;
  }
  return left[0] ? { machine: left[0], to: task } : null;
}

/// Picks as a client sent them, checked for shape, or null.
export function readPicks(given: unknown): Picks | null {
  if (typeof given !== "object" || !given || Array.isArray(given)) return null;
  const word = (v: unknown): v is string => typeof v === "string" && v.length > 0 && v.length <= 200;
  const picks: Picks = {};
  for (const [key, value] of Object.entries(given)) {
    if (value === null) continue;
    if (key === "to") {
      if (value === "task") picks.to = "task";
      else if (typeof value === "object" && word(value.machine) && word(value.bot)) picks.to = { machine: value.machine, bot: value.bot };
      else return null;
    } else if ((key === "machine" || key === "project" || key === "agent" || key === "model" || key === "effort") && word(value)) {
      if (key === "effort" && !EFFORTS.includes(value)) return null;
      picks[key] = value;
    } else return null;
  }
  return picks;
}
