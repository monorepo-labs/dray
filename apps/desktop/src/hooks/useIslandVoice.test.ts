import { act } from "react";
import { afterEach, expect, test, vi } from "vitest";

import { useIslandVoice } from "@/hooks/useIslandVoice";
import { renderHook } from "@/test/renderHook";

type Call = { cmd: string; ok: (answer?: unknown) => Promise<void> };
const { calls, invoke } = vi.hoisted(() => {
  const calls: Call[] = [];
  const invoke = (cmd: string) =>
    new Promise((resolve) => calls.push({ cmd, ok: (answer) => act(async () => resolve(answer)) }));
  return { calls, invoke };
});
vi.mock("@/lib/transport", () => ({ invoke }));

const FAILED = { state: "failed", done: 0, total: 10 };
const next = (cmd: string) => {
  const at = calls.findIndex((c) => c.cmd === cmd);
  if (at < 0) throw new Error(`no ${cmd} is out`);
  return calls.splice(at, 1)[0];
};
const out = () => calls.map((c) => c.cmd);
afterEach(() => void (calls.length = 0));

test("a retry is not switched off by the failure before it", async () => {
  const off = vi.fn();
  const hook = await renderHook(() => useIslandVoice(off), null);
  await next("island_voice_model").ok(FAILED);
  expect(off).toHaveBeenCalledTimes(1);

  await act(async () => void hook.now().want());
  await next("island_voice_model").ok(FAILED);
  expect(hook.now().downloading).toBe(true);
  // Nothing is read until the download has started, or it reads as failed yet.
  expect(out()).toEqual(["download_island_voice_model"]);
  await next("download_island_voice_model").ok();
  await next("island_voice_model").ok({ state: "downloading", done: 1, total: 10 });
  expect(off).toHaveBeenCalledTimes(1);
  await hook.unmount();
});

test("a read out as the switch goes on can't put it off", async () => {
  const off = vi.fn();
  const hook = await renderHook(() => useIslandVoice(off), null);
  const before = next("island_voice_model");
  await act(async () => void hook.now().want());
  await before.ok(FAILED);
  expect(off).not.toHaveBeenCalled();
  await hook.unmount();
});
