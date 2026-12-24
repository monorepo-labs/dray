import { expect, it } from "vitest";

import { IS_MAC } from "@/lib/platform";
import { selectsAll } from "@/lib/selectAll";

const press = { key: "a", metaKey: IS_MAC, ctrlKey: !IS_MAC, altKey: false, shiftKey: false, inField: false };

it("takes select-all from the page but never from a field", () => {
  expect(selectsAll(press)).toBe(true);
  expect(selectsAll({ ...press, inField: true })).toBe(false);
  expect(selectsAll({ ...press, shiftKey: true })).toBe(false);
  expect(selectsAll({ ...press, metaKey: false, ctrlKey: false })).toBe(false);
  expect(selectsAll({ ...press, key: "b" })).toBe(false);
});
