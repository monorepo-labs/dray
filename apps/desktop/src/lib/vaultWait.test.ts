import { expect, test } from "vitest";

import { waitIn, waitWords } from "./vaultWait";

test("counts minutes down, then the last one in seconds", () => {
  expect([240, 181, 61, 60, 59, 1].map(waitWords)).toEqual(
    ["4 min", "4 min", "2 min", "1 min", "59 sec", "1 sec"].map((left) => `Too many tries. Try again in ${left}.`),
  );
});

test("reads the wait out of a server's words and no other error's", () => {
  expect(waitIn("Too many tries. Try again in 4 min.")).toBe(240);
  expect(waitIn("Too many tries. Try again in 45 sec.")).toBe(45);
  expect(waitIn("wrong passphrase")).toBeNull();
});
