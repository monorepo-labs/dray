import { beforeEach, describe, expect, it, vi } from "vitest";

import { EMPTY, unsettled, written } from "@/lib/longReply";

import {
  appendStreamingText,
  peekStreamingBlock,
  retireStreamingBlock,
  startStreamingBlock,
} from "./useStreamingBlock";

const frames = vi.fn(() => 1);
vi.stubGlobal("requestAnimationFrame", frames);
vi.stubGlobal("cancelAnimationFrame", () => {});

const open = (id: string) =>
  startStreamingBlock(id, { index: 0, type: "text", text: "", name: null, callId: null });

describe("streaming block", () => {
  beforeEach(() => {
    retireStreamingBlock("s");
    frames.mockClear();
  });

  it("knows it holds text from the deltas alone", () => {
    open("s");
    appendStreamingText("s", 0, " \n");
    expect(peekStreamingBlock("s")?.filled).toBe(false);
    appendStreamingText("s", 0, "Hi");
    appendStreamingText("s", 0, " ");
    expect(peekStreamingBlock("s")).toMatchObject({ text: " \nHi ", filled: true });
  });

  it("asks for no frame once an undrawn block holds text", () => {
    open("s");
    appendStreamingText("s", 0, "Hi");
    expect(frames).toHaveBeenCalledTimes(1);
    frames.mockClear();
    appendStreamingText("s", 0, " there");
    expect(frames).not.toHaveBeenCalled();
    expect(peekStreamingBlock("s")?.text).toBe("Hi there");
  });

  it("settles finished blocks and keeps the rest as the tail", () => {
    const reply =
      "# Plan\n\nFirst a paragraph.\n\n1. one\n2. two\n\n3. three\n\n```ts\nconst a = 1;\n\nconst b = 2;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nLast words.";
    open("s");
    // Three characters a delta, so blocks finish at every kind of boundary.
    for (let i = 0; i < reply.length; i += 3) {
      appendStreamingText("s", 0, reply.slice(i, i + 3));
      const b = peekStreamingBlock("s")!;
      expect(b.reply.settled.map(written).join("") + unsettled(b.reply)).toBe(b.text);
    }
    const b = peekStreamingBlock("s")!;
    expect(b.reply.settled.map((s) => written(s).trim())).toEqual([
      "# Plan",
      "First a paragraph.",
      "1. one\n2. two\n\n3. three",
      "```ts\nconst a = 1;\n\nconst b = 2;\n```",
    ]);
    expect(unsettled(b.reply).trim()).toBe("| a | b |\n|---|---|\n| 1 | 2 |\n\nLast words.");
  });

  it("settles nothing in a thinking block", () => {
    startStreamingBlock("s", { index: 0, type: "thinking", text: "", name: null, callId: null });
    appendStreamingText("s", 0, "a\n\nb\n\nc\n\nd");
    expect(peekStreamingBlock("s")).toMatchObject({ text: "a\n\nb\n\nc\n\nd", reply: EMPTY });
  });
});
