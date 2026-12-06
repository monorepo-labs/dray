import { beforeEach, describe, expect, it, vi } from "vitest";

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
});
