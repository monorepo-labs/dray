import { expect, test, vi } from "vitest";

import { ModelRow } from "@/components/settings/TranscriptionSettings";
import { find } from "@/test/find";

vi.mock("@/lib/sound", () => ({ playDictationSound: () => {} }));

const onSelect = vi.fn();
const row = ModelRow({
  model: { id: "m", name: "Small", repo: "r", languages: "English", sizeBytes: 1e6, speed: 1, accuracy: 1 } as never,
  installed: true,
  selected: false,
  recommended: false,
  confirming: false,
  onSelect,
  onDownload: () => {},
  onCancelDownload: () => {},
  onAskDelete: () => {},
  onDelete: () => {},
  onKeepIt: () => {},
});

test("Enter on a model's Delete button is not a pick of the model", () => {
  const { onKeyDown } = find(row, (p) => p.role === "radio") as { onKeyDown: (e: unknown) => void };
  const self = {};
  const onButton = { key: "Enter", target: {}, currentTarget: self, preventDefault: vi.fn() };
  onKeyDown(onButton);
  expect(onButton.preventDefault).not.toHaveBeenCalled();
  expect(onSelect).not.toHaveBeenCalled();

  onKeyDown({ key: "Enter", target: self, currentTarget: self, preventDefault: () => {} });
  expect(onSelect).toHaveBeenCalledTimes(1);
});
