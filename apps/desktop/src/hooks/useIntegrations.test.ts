import { act } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { useIntegrations } from "@/hooks/useIntegrations";
import { renderHook } from "@/test/renderHook";

type Call = { cmd: string; ok: (answer: unknown) => Promise<void> };

const { calls, invoke, listen, heard } = vi.hoisted(() => {
  const calls: Call[] = [];
  const heard = new Map<string, () => void>();
  const invoke = (cmd: string) =>
    new Promise((resolve) => calls.push({ cmd, ok: (answer) => act(async () => resolve(answer)) }));
  const listen = (event: string, on: () => void) => {
    heard.set(event, on);
    return Promise.resolve(() => {});
  };
  return { calls, invoke, listen, heard };
});

vi.mock("@/lib/transport", () => ({ invoke, listen }));

const LINEAR = { tracker: "linear", userId: "", userName: "", orgName: "" };
const JIRA = { id: "jira", name: "Jira", icon: null, account: null, fields: [], scopes: [], commands: [] };
const view = (linear: boolean, plugins: unknown[]) => ({
  linear: linear ? LINEAR : null,
  github: null,
  gitlab: null,
  gitlabReading: false,
  off: [],
  on: [],
  plugins,
});

let hook: Awaited<ReturnType<typeof renderHook<null, ReturnType<typeof useIntegrations>>>>;
const shown = () => [hook.now().connected.linear, hook.now().integrations?.plugins.map((p) => p.id)];

function next(cmd: string): Call {
  const at = calls.findIndex((c) => c.cmd === cmd);
  if (at < 0) throw new Error(`no ${cmd} is out: ${calls.map((c) => c.cmd).join(", ")}`);
  return calls.splice(at, 1)[0];
}

beforeEach(async () => {
  hook = await renderHook(() => useIntegrations(true), null);
});

afterEach(async () => {
  await hook.unmount();
  calls.length = 0;
});

test("a plugin installed while an older read is out shows", async () => {
  const before = next("get_integrations");
  await act(async () => heard.get("plugins_changed")?.());
  await next("get_integrations").ok(view(true, [JIRA]));
  await before.ok(view(true, []));
  expect(shown()).toEqual([true, ["jira"]]);
});

test("a plugin installed while a tracker is being disconnected shows", async () => {
  await next("get_integrations").ok(view(true, []));
  await act(async () => void hook.now().disconnect("linear"));
  const off = next("disconnect_linear");
  await act(async () => heard.get("plugins_changed")?.());
  await next("get_integrations").ok(view(true, [JIRA]));
  // From before the plugin was there.
  await off.ok(view(false, []));
  await next("get_integrations").ok(view(false, [JIRA]));
  expect(shown()).toEqual([false, ["jira"]]);
});
