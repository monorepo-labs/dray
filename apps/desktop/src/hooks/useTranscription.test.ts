import { act } from "react";
import { expect, test, vi } from "vitest";

import { useTranscriptionSettings } from "@/hooks/useTranscription";
import { renderHook } from "@/test/renderHook";

const { heard, invoke } = vi.hoisted(() => ({ heard: new Map<string, (e: unknown) => void>(), invoke: vi.fn() }));
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  invoke,
  listen: (event: string, on: (e: unknown) => void) => {
    heard.set(event, on);
    return Promise.resolve(() => {});
  },
}));
vi.mock("@/lib/servers", () => ({ useServers: () => [] }));
vi.mock("@/lib/sound", () => ({ playDictationSound: () => {} }));

const STATUS = { installed: [], downloads: [], models: [] };

test("a failed download keeps why until the next try", async () => {
  let fail!: (e: string) => void;
  invoke.mockImplementation((cmd: string) =>
    cmd === "download_transcription_model" ? new Promise((_, no) => (fail = no)) : Promise.resolve(STATUS),
  );
  const hook = await renderHook(() => useTranscriptionSettings(false), null);
  const row = () => hook.now().downloads.local?.m;

  await act(async () => void hook.now().download("local", "m"));
  await act(async () =>
    heard.get("transcription_download_progress")?.({ server: "local", payload: { modelId: "m", received: 0, total: 10, error: "No network." } }),
  );
  await act(async () => fail("No network."));
  expect(row()?.error).toBe("No network.");

  await act(async () => void hook.now().download("local", "m"));
  expect(row()).toEqual({ received: 0, total: 1 });
  await act(async () => fail("Still none."));
  expect(row()?.error).toBe("Still none.");
  await hook.unmount();
});
