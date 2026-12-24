import { act } from "react";
import { afterEach, expect, test, vi } from "vitest";

import AgentSignIn from "@/components/AgentSignIn";
import type { SignInAgent } from "@/lib/cloudBots";
import { find } from "@/test/find";
import { renderHook } from "@/test/renderHook";

const { login } = vi.hoisted(() => ({ login: { start: vi.fn(), finish: vi.fn(), wait: vi.fn(), cancel: vi.fn(() => Promise.resolve()) } }));
vi.mock("@/lib/cloudBots", () => ({ agentLogin: login, harnessOfSignIn: () => null, signInLabel: () => "Claude Code" }));
vi.mock("@/lib/boat", () => ({ asleepById: () => false, resumeToLook: vi.fn() }));
vi.mock("@/lib/transport", () => ({ LOCAL: "local", invoke: vi.fn(() => Promise.resolve([])) }));
vi.mock("@/lib/servers", () => ({ serverName: (id: string) => id }));
vi.mock("@/components/settings/SignInMethod", () => ({ keyReady: () => false, NO_KEY: {}, SignInChoice: () => null, useSignInChoices: () => [] }));
vi.mock("@/components/ServerUpdateLine", () => ({ FailureLine: () => null }));
vi.mock("@/lib/secretKeys", () => ({ keepCaret: () => {} }));
vi.mock("@/lib/serverUpdate", () => ({ ServerTooOld: class {} }));

const open = (agent: SignInAgent | null) =>
  renderHook((agent: SignInAgent | null) => AgentSignIn({ server: "s", agent, onClose: () => {} }), agent);
const label = (tree: unknown, name: string) => find(tree, (p) => p["aria-label"] === name) as never;
const code = (tree: unknown) => label(tree, "Code") as { value: string; onChange: (e: unknown) => void };
const submit = (tree: unknown) =>
  act(async () =>
    (find(tree, (p) => "onSubmit" in p) as { onSubmit: (e: unknown) => void }).onSubmit({ preventDefault() {} }),
  );

afterEach(() => void vi.clearAllMocks());

test("a code refused after the sign-in closed starts no other login", async () => {
  let refuse!: (e: string) => void;
  login.start.mockResolvedValue({ url: "https://x" });
  login.finish.mockReturnValue(new Promise((_, no) => (refuse = no)));
  const hook = await open("claude");
  await act(async () => code(hook.now()).onChange({ target: { value: "abc" } }));
  await submit(hook.now());
  expect(login.finish).toHaveBeenCalledTimes(1);

  await hook.rerender(null);
  expect(login.cancel).toHaveBeenCalledTimes(1);
  await act(async () => refuse("Invalid code"));
  expect(login.start).toHaveBeenCalledTimes(1);
  await hook.unmount();
});

test("a code refused while open gets a fresh link", async () => {
  login.start.mockResolvedValue({ url: "https://x" });
  login.finish.mockRejectedValue("Invalid code");
  const hook = await open("claude");
  await act(async () => code(hook.now()).onChange({ target: { value: "abc" } }));
  await submit(hook.now());
  expect(login.start).toHaveBeenCalledTimes(2);
  await hook.unmount();
});

test("the next sign-in waits for the last one's cancel to land", async () => {
  let landed!: () => void;
  login.start.mockResolvedValue({ url: "https://x" });
  const hook = await open("claude");
  login.cancel.mockReturnValueOnce(new Promise<void>((yes) => (landed = yes)));
  await hook.rerender("antigravity");
  expect(login.start).toHaveBeenCalledTimes(1);
  await act(async () => landed());
  expect(login.start).toHaveBeenCalledTimes(2);
  await hook.unmount();
});

test("the next sign-in starts with no Copy tick", async () => {
  vi.stubGlobal("navigator", { clipboard: { writeText: () => Promise.resolve() } });
  login.start.mockResolvedValue({ url: "https://x", code: "ABCD-1234" });
  login.wait.mockReturnValue(new Promise(() => {}));
  const hook = await open("codex");
  const tick = () => (label(hook.now(), "Copy") as { children: { type: { displayName?: string } } }).children.type;
  const copy = tick();
  await act(async () => (label(hook.now(), "Copy") as { onClick: () => void }).onClick());
  expect(tick()).not.toBe(copy);

  await hook.rerender("gh");
  expect(tick()).toBe(copy);
  await hook.unmount();
  vi.unstubAllGlobals();
});
