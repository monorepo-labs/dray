import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { Arriving, Reactable, ReactionsContext } from "@/components/chat/Reactions";
import { ReplyContext } from "@/components/chat/Replies";
import type { AgentEvent } from "@/types/events";

const event = { id: "e1", ts: "", payload: { type: "assistant_text", text: "Hi" } } as unknown as AgentEvent;

describe("Arriving", () => {
  it.each([
    [true, true],
    [true, false],
    [false, true],
    [false, false],
  ])("keeps the room the landed reply's buttons take (react %s, reply %s)", (react, reply) => {
    const room = (row: React.ReactNode) =>
      renderToStaticMarkup(
        <ReactionsContext value={{ mine: new Map(), react: react ? () => {} : null }}>
          <ReplyContext value={reply ? () => {} : null}>{row}</ReplyContext>
        </ReactionsContext>,
      ).match(/size-7 shrink-0/g)?.length ?? 0;
    expect(room(<Arriving>Hi</Arriving>)).toBe(room(<Reactable event={event}>Hi</Reactable>));
  });
});
