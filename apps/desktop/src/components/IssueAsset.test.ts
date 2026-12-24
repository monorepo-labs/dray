import { act } from "react";
import { expect, test, vi } from "vitest";

import { IssueImage } from "@/components/IssueAsset";
import { newIssueGeneration } from "@/lib/issue";
import { find } from "@/test/find";
import { renderHook } from "@/test/renderHook";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock("@/lib/transport", () => ({ invoke, listen: () => Promise.resolve(() => {}) }));

test("an image asked for again on a new sign-in doesn't take the old one's refusal", async () => {
  const answers: { ok: (asset: unknown) => void; fail: (e: unknown) => void }[] = [];
  invoke.mockImplementation(() => new Promise((ok, fail) => answers.push({ ok, fail })));

  const image = await renderHook(() => IssueImage({ src: "https://x/1.png" }), undefined);
  await act(async () => void newIssueGeneration());
  await act(async () => answers[0].fail("refused"));
  expect(answers).toHaveLength(2);

  await act(async () => answers[1].ok({ mime: "image/png", bytes: 1, dataUrl: "data:new" }));
  expect(find(image.now(), (p) => p.src === "data:new")).not.toBeNull();
  await image.unmount();
});
