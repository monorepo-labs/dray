import { expect, test } from "vitest";

import { lineUp } from "@/lib/sendLine";

test("sends to one session go one at a time, in the order they were typed", async () => {
  const went: string[] = [];
  const send = async (id: string, name: string, ms: number) => {
    const { ahead, leave } = lineUp(id);
    await ahead;
    await new Promise((resolve) => setTimeout(resolve, ms));
    went.push(name);
    leave(true);
  };
  await Promise.all([send("a", "first", 20), send("a", "second", 5), send("a", "third", 0), send("b", "other", 0)]);
  expect(went).toEqual(["other", "first", "second", "third"]);
});

test("a start that failed is told to every send waiting on it, and not to a retry", async () => {
  const start = lineUp("c");
  const second = lineUp("c");
  const third = lineUp("c");
  start.leave(false);
  expect(await second.ahead).toBe(false);
  second.leave(false);
  expect(await third.ahead).toBe(false);
  third.leave(false);
  expect(await lineUp("c").ahead).toBe(true);
});
