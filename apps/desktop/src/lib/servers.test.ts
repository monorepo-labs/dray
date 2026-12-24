import { describe, expect, it } from "vitest";

import { mergeFrom } from "@/lib/servers";
import { LOCAL, qualify } from "@/lib/transport";

const order = ["mac", "box"];
const here = "/here";
const mac = qualify("/mac", "mac");
const box = qualify("/box", "box");
const path = (p: string) => p;

describe("mergeFrom", () => {
  it("draws the same order whichever server answers last", () => {
    const answers: [string, string[]][] = [[LOCAL, [here]], ["mac", [mac]], ["box", [box]]];
    for (const [a, b, c] of [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]]) {
      const list = [a, b, c].reduce<string[]>((prev, i) => mergeFrom(prev, answers[i][0], answers[i][1], path, order), []);
      expect(list).toEqual([here, mac, box]);
    }
  });

  it("replaces a server's own share in place", () => {
    const two = qualify("/mac-two", "mac");
    expect(mergeFrom([here, mac, box], "mac", [two, mac], path, order)).toEqual([here, two, mac, box]);
    expect(mergeFrom([here, mac, box], "mac", [], path, order)).toEqual([here, box]);
  });

  it("puts a server the list does not know last", () => {
    const odd = qualify("/odd", "odd");
    expect(mergeFrom([here, odd], "box", [box], path, order)).toEqual([here, box, odd]);
  });
});
